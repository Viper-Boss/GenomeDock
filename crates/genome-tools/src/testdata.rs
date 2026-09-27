// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Deterministic synthetic test data (no personal data): a small random
//! reference and paired-end reads sampled from it, as SAM text.

use std::fmt::Write as _;

/// Tiny deterministic PRNG (xorshift) so fixtures are reproducible.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

pub fn random_seq(rng: &mut Rng, len: usize) -> Vec<u8> {
    (0..len).map(|_| b"ACGT"[rng.below(4) as usize]).collect()
}

/// FASTA text with 60-column lines.
pub fn fasta(contigs: &[(String, Vec<u8>)]) -> String {
    let mut s = String::new();
    for (name, seq) in contigs {
        let _ = writeln!(s, ">{name} synthetic test contig");
        for chunk in seq.chunks(60) {
            s.push_str(std::str::from_utf8(chunk).unwrap());
            s.push('\n');
        }
    }
    s
}

/// Coordinate-sorted paired-end SAM (read length 50, insert 200).
/// `md5s` are the M5 digests for the @SQ lines.
pub fn paired_sam(contigs: &[(String, Vec<u8>)], md5s: &[String], pairs_per_contig: usize, rng: &mut Rng) -> String {
    const RL: usize = 50;
    const INS: usize = 200;
    let mut s = String::from("@HD\tVN:1.6\tSO:coordinate\n");
    for ((name, seq), md5) in contigs.iter().zip(md5s) {
        let _ = writeln!(s, "@SQ\tSN:{name}\tLN:{}\tM5:{md5}", seq.len());
    }
    s.push_str("@RG\tID:synthetic\tSM:SYNTHETIC_SAMPLE\tPL:ILLUMINA\n");
    let qual = "I".repeat(RL);
    let mut records: Vec<(usize, usize, String)> = Vec::new();
    for (ci, (name, seq)) in contigs.iter().enumerate() {
        for i in 0..pairs_per_contig {
            let start = rng.below((seq.len() - INS) as u64) as usize;
            let mate = start + INS - RL;
            let qn = format!("pair{ci}_{i}");
            let r1 = std::str::from_utf8(&seq[start..start + RL]).unwrap().to_string();
            // SAM stores reverse-strand reads as forward reference sequence;
            // flag 147 marks the mate as reverse complemented.
            let r2_fwd = std::str::from_utf8(&seq[mate..mate + RL]).unwrap().to_string();
            records.push((
                ci,
                start,
                format!(
                    "{qn}\t99\t{name}\t{}\t60\t{RL}M\t=\t{}\t{INS}\t{r1}\t{qual}\tRG:Z:synthetic",
                    start + 1,
                    mate + 1
                ),
            ));
            records.push((
                ci,
                mate,
                format!(
                    "{qn}\t147\t{name}\t{}\t60\t{RL}M\t=\t{}\t-{INS}\t{r2_fwd}\t{qual}\tRG:Z:synthetic",
                    mate + 1,
                    start + 1
                ),
            ));
        }
    }
    records.sort_by_key(|(c, p, _)| (*c, *p));
    for (_, _, r) in records {
        s.push_str(&r);
        s.push('\n');
    }
    s
}
