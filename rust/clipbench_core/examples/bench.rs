// cargo run --release --example bench -- path/to/inputs.json [kind] [runs]
// Times Video::suggest alone (no Python), on inputs saved by bench.py --save.
use clipbench_core::score::{Cue, Video};
use std::time::Instant;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let d: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
    let kind = args.get(2).cloned().unwrap_or("speech".into());
    let cues: Vec<Cue> = d["cues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            Cue::new(
                c[0].as_f64().unwrap(),
                c[1].as_f64().unwrap(),
                c[2].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let peaks: Vec<i64> = d["peaks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_i64().unwrap())
        .collect();
    let scenes: Vec<f64> = d["scenes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    let m: Vec<i64> = d["motion"]["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_i64().unwrap())
        .collect();
    let v = Video::new(
        cues,
        d["dur"].as_f64().unwrap(),
        scenes,
        peaks,
        d["per_sec"].as_f64().unwrap(),
        Some((m, 4.0)),
        true,
    );
    let n: usize = args.get(3).map(|s| s.parse().unwrap()).unwrap_or(200);
    let t = Instant::now();
    let mut k = 0;
    for _ in 0..n {
        k += v.suggest(&kind, false).len();
    }
    println!(
        "{} runs, {:.3} ms each ({})",
        n,
        t.elapsed().as_secs_f64() * 1000.0 / n as f64,
        k
    );
}
