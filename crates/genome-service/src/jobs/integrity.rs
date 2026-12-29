// SPDX-License-Identifier: AGPL-3.0-only
//! Local alignment integrity checks. No SAM rows are captured or logged.
use super::*;
use genome_tools::{runner::StdoutSink, samtools::Tools};
use ring::digest::{Context, SHA256};
use std::sync::OnceLock;

pub(super) fn applies(kind: JobKind) -> bool {
    matches!(
        kind,
        JobKind::CramToBam | JobKind::BamToCram | JobKind::BamToSam | JobKind::SamToBam | JobKind::ToFastq
    )
}

pub(super) async fn preflight(ctx: &Ctx, tools: &Tools, f: &FileRecord, path: &Path) -> FResult<delivery::Input> {
    let source = delivery::Input::open(ctx, f)?;
    if matches!(f.format, FileFormat::Bam | FileFormat::Cram) {
        let mut cmd = tools.sam().arg("quickcheck");
        if f.header.as_ref().is_some_and(|h| h.sequences.is_empty()) {
            cmd = cmd.arg("-u");
        }
        match ctx.run_tools(vec![cmd.arg(path)], "input_quickcheck", None, vec![]).await {
            Ok(_) => (),
            Err(Fail::Cancelled) => return Err(Fail::Cancelled),
            Err(_) => return Err(AppError::new(ErrorCode::ChecksumFailed).with_messages(
                "输入文件未通过完整性检查，可能缺少文件头或结尾标记。请核对原件和提供方校验值，未生成输出。",
                "Input integrity check failed. The header or end marker may be missing. Check the original and its provider checksum. No output was published."
            ).into()),
        }
    }
    Ok(source)
}

#[derive(Debug, PartialEq)]
struct Summary {
    count: u64,
    digest: [u8; 32],
}

// Compare eleven mandatory SAM fields in order. Optional fields such as MD
// and NM may be regenerated during CRAM decoding. Never buffer a whole read.
struct Scan {
    hash: Context,
    tabs: usize,
    pending: bool,
    count: u64,
    result: Arc<OnceLock<Summary>>,
}

impl Scan {
    fn new(result: Arc<OnceLock<Summary>>) -> Self {
        Self {
            hash: Context::new(&SHA256),
            tabs: 0,
            pending: false,
            count: 0,
            result,
        }
    }
}

impl StdoutSink for Scan {
    fn consume(&mut self, chunk: &[u8]) -> bool {
        for part in chunk.split_inclusive(|b| *b == b'\n') {
            let end = part.ends_with(b"\n");
            let row = &part[..part.len() - usize::from(end)];
            if self.tabs < 11 {
                let mut until = row.len();
                for (i, b) in row.iter().enumerate() {
                    if *b == b'\t' {
                        self.tabs += 1;
                        if self.tabs == 11 {
                            until = i;
                            break;
                        }
                    }
                }
                self.hash.update(&row[..until]);
            }
            if end {
                if self.tabs < 10 {
                    return false;
                }
                self.count += 1;
                self.hash.update(b"\n");
                self.tabs = 0;
            }
            self.pending = !end;
        }
        true
    }

    fn finish(self: Box<Self>) -> bool {
        !self.pending
            && self
                .result
                .set(Summary {
                    count: self.count,
                    digest: self.hash.finish().as_ref().try_into().unwrap(),
                })
                .is_ok()
    }
}

async fn read(ctx: &Ctx, tools: &Tools, path: &Path, reference: Option<&Path>, stage: &str) -> FResult<Summary> {
    ctx.check_cancel()?;
    let result = Arc::new(OnceLock::new());
    let mut cmd = tools
        .sam()
        .args(["view", "--no-PG", "-@", &ctx.threads().saturating_sub(1).to_string()]);
    if let Some(reference) = reference {
        cmd = cmd.arg("-T").arg(reference);
    }
    let output = ctx
        .run_tools_stream(
            vec![cmd.arg(path)],
            stage,
            Some(path.into()),
            vec![],
            Some(Box::new(Scan::new(result.clone()))),
        )
        .await?;
    if !output.stderr_tail.is_empty() {
        return Err(AppError::new(ErrorCode::ChecksumFailed)
            .with_messages(
                "核对读段时工具发出警告，请检查输入文件、参考和索引。未发布输出。",
                "Read verification produced a warning. Check the input, reference and index. No output was published.",
            )
            .into());
    }
    Arc::into_inner(result)
        .and_then(OnceLock::into_inner)
        .ok_or_else(|| AppError::new(ErrorCode::ChecksumFailed).into())
}

pub(super) async fn compare(
    ctx: &Ctx,
    tools: &Tools,
    input: &Path,
    output: &Path,
    reference: Option<&Path>,
) -> FResult<u64> {
    let original = read(ctx, tools, input, reference, "verify_input_reads").await?;
    let converted = read(ctx, tools, output, reference, "verify_output_reads").await?;
    if original != converted {
        return Err(AppError::new(ErrorCode::ChecksumFailed)
            .with_messages(
                "转换前后读段数量、顺序或核心字段不一致，未发布输出。",
                "Read counts, order or core fields changed during conversion. No output was published.",
            )
            .into());
    }
    Ok(original.count)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scan(data: &[u8], chunk: usize) -> Option<Summary> {
        let result = Arc::new(OnceLock::new());
        let mut s = Box::new(Scan::new(result.clone()));
        if !data.chunks(chunk).all(|p| s.consume(p)) || !s.finish() {
            return None;
        }
        Arc::into_inner(result)?.into_inner()
    }
    #[test]
    fn compare_core_fields_even_across_pipe_boundaries() {
        let row = b"read\t0\tchr1\t1\t60\t2M\t*\t0\t0\tAC\tII\n";
        let tagged = b"read\t0\tchr1\t1\t60\t2M\t*\t0\t0\tAC\tII\tNM:i:0\n";
        let changed = b"read\t0\tchr1\t1\t60\t2M\t*\t0\t0\tAG\tII\n";
        let expected = scan(row, 65536).unwrap();
        for size in 1..=tagged.len() {
            assert_eq!(scan(tagged, size).unwrap(), expected);
        }
        assert_ne!(scan(changed, 3).unwrap(), expected);
        assert_ne!(scan(&[&row[..], &row[..]].concat(), 4), Some(expected));
        assert!(scan(b"short\n", 3).is_none());
        assert!(scan(b"unterminated", 3).is_none());
        assert!(scan(&row[..row.len() - 1], 1).is_none());
    }
}
