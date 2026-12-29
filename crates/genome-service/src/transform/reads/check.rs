// SPDX-License-Identifier: AGPL-3.0-only
//! Coordinate sorting changes read order. Compare each mate separately,
//! preserving the association between name, original sequence and full quality.
//! A check against accidental conversion loss, not an authenticity proof.
use genome_tools::runner::StdoutSink;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Content {
    records: u64,
    sums: [u64; 4],
}

impl Content {
    pub(super) fn add(&mut self, id: &[u8], sequence: &[u8], quality: &[u8]) {
        // All fields have already been checked to contain no line separators.
        let digest = Sha256::new()
            .chain_update(id)
            .chain_update(b"\n")
            .chain_update(sequence)
            .chain_update(b"\n+\n")
            .chain_update(quality)
            .chain_update(b"\n")
            .finalize();
        for (sum, bytes) in self.sums.iter_mut().zip(digest.as_chunks::<8>().0) {
            *sum = sum.wrapping_add(u64::from_le_bytes(*bytes));
        }
        self.records += 1;
    }

    pub(super) fn verifier(&self) -> Box<dyn StdoutSink> {
        Box::new(Verifier {
            expected: *self,
            decoded: Content::default(),
            lines: Default::default(),
            field: 0,
        })
    }
}

// samtools fastq -n emits four lines in the read's original orientation.
// Do not normalize the decoded data again: any new suffix, truncation, etc.
// must fail the comparison. At most one short read is buffered.
struct Verifier {
    expected: Content,
    decoded: Content,
    lines: [Vec<u8>; 4],
    field: usize,
}

impl StdoutSink for Verifier {
    fn consume(&mut self, chunk: &[u8]) -> bool {
        for part in chunk.split_inclusive(|&b| b == b'\n') {
            let line = &mut self.lines[self.field];
            if line.len() + part.len() > [255, 1000, 1, 1000][self.field] + 2 {
                return false;
            }
            line.extend_from_slice(part);
            if line.last() != Some(&b'\n') {
                continue;
            }
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            self.field += 1;
            if self.field == 4 {
                let [id, sequence, plus, quality] = &self.lines;
                if !id.starts_with(b"@")
                    || !(2..=255).contains(&id.len())
                    || !id.iter().all(u8::is_ascii_graphic)
                    || !(30..=1000).contains(&sequence.len())
                    || !sequence.iter().all(|b| b"ACGTN".contains(b))
                    || plus != b"+"
                    || quality.len() != sequence.len()
                    || !quality.iter().all(u8::is_ascii_graphic)
                    || self.decoded.records >= self.expected.records
                {
                    return false;
                }
                self.decoded.add(id, sequence, quality);
                self.field = 0;
                for line in &mut self.lines {
                    line.clear();
                }
            }
        }
        true
    }

    fn finish(self: Box<Self>) -> bool {
        self.field == 0 && self.lines[0].is_empty() && self.decoded.records > 0 && self.decoded == self.expected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, seq: &str, qual: &str) -> String {
        format!("@{id}\n{seq}\n+\n{qual}\n")
    }

    fn matches(content: Content, decoded: &str) -> bool {
        let mut sink = content.verifier();
        decoded.as_bytes().chunks(7).all(|part| sink.consume(part)) && sink.finish()
    }

    #[test]
    fn record_order_can_change_but_not_associations_or_tail_qualities() {
        let (a, b, low, high) = ("A".repeat(30), "C".repeat(30), "!".repeat(30), "I".repeat(30));
        let mut content = Content::default();
        content.add(b"@a", a.as_bytes(), low.as_bytes());
        content.add(b"@b", b.as_bytes(), high.as_bytes());
        let first = record("a", &a, &low);
        let second = record("b", &b, &high);
        let reversed = second.clone() + &first;
        assert!(matches(content, &reversed));
        assert!(matches(content, &reversed.replace('\n', "\r\n")));
        assert!(!matches(content, &(record("a", &b, &high) + &record("b", &a, &low))));
        assert!(!matches(content, &(record("a", &a, &high) + &record("b", &b, &low))));
        assert!(!matches(content, &(record("a", &a, &("!".repeat(29) + "I")) + &second)));
        assert!(!matches(content, &first));
        assert!(!matches(content, &(first.clone() + &first)));
        assert!(!matches(content, &(reversed.clone() + &first)));
        assert!(!matches(content, reversed.trim_end()));
        assert!(!matches(content, &(reversed + "@")));
    }

    #[test]
    fn rejects_empty_and_unbounded_stdout() {
        let content = Content::default();
        assert!(!matches(content, ""));
        let mut sink = content.verifier();
        assert!(!sink.consume(&[b'a'; 258]));
    }
}
