use std::time::Instant;
fn main() {
    let raw = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let mut chunks = Vec::new();
    let mut p = &raw[..];
    while !p.is_empty() {
        let n = |at: usize| u32::from_le_bytes(p[at..at + 4].try_into().unwrap()) as usize;
        let (a, b) = (n(0), n(4));
        chunks.push((&p[8..8 + a], &p[8 + a..8 + a + b]));
        p = &p[8 + a + b..];
    }
    let bytes: usize = chunks.iter().map(|c| c.0.len()).sum();
    println!("{} chunks, {} MB raw, {} MB deflated", chunks.len(), bytes >> 20, chunks.iter().map(|c| c.1.len()).sum::<usize>() >> 20);
    let (mut a, mut b, mut c) = (deflate_a::Deflater::new(), deflate_b::Deflater::new(), deflate_c::Deflater::new());
    let mut out = Vec::with_capacity(16 << 20);
    let mut best = [f64::MAX; 3];
    for round in 0..7 {
        for i in 0..3 {
            let v = (i + round) % 3;
            let mut differ = 0;
            let mut t = 0.0;
            for (raw, want) in &chunks {
                out.clear();
                let s = Instant::now();
                match v { 0 => a.zlib(raw, &mut out), 1 => b.zlib(raw, &mut out), _ => c.zlib(raw, &mut out) }
                t += s.elapsed().as_secs_f64();
                differ += usize::from(out != *want);
            }
            assert_eq!(differ, 0, "variant {v}: chunks with other bytes");
            best[v] = best[v].min(t);
        }
    }
    for (n, t) in ["now", "4-byte tail", "4-byte tail, padded window"].iter().zip(best) {
        println!("{n}: {:.1} us/chunk, {:.0} MB/s, {:+.1}%", t * 1e6 / chunks.len() as f64, bytes as f64 / 1e6 / t, 100.0 * (t / best[0] - 1.0));
    }
}
