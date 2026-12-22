use std::env;
use std::thread;

fn compute_rows(y_start: usize, y_end: usize, size: usize) -> (u64, u64) {
    let max_iter = 100usize;
    let inv = 2.0 / (size as f64);
    let mut in_set = 0u64;
    let mut total_iters = 0u64;
    for y in y_start..y_end {
        let ci = (y as f64) * inv - 1.0;
        for x in 0..size {
            let cr = (x as f64) * inv - 1.5;
            let mut zr = 0.0f64;
            let mut zi = 0.0f64;
            let mut iter = 0usize;
            while iter < max_iter {
                let zr2 = zr * zr;
                let zi2 = zi * zi;
                if zr2 + zi2 > 4.0 {
                    break;
                }
                zi = 2.0 * zr * zi + ci;
                zr = zr2 - zi2 + cr;
                iter += 1;
            }
            total_iters += iter as u64;
            if iter == max_iter {
                in_set += 1;
            }
        }
    }
    (in_set, total_iters)
}

fn main() {
    let size = env::args()
        .nth(1)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(4000);
    let workers = thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let chunk = (size + workers - 1) / workers;
    let (in_set, total_iters) = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for w in 0..workers {
            let ys = w * chunk;
            let ye = (ys + chunk).min(size);
            if ys < ye {
                handles.push(scope.spawn(move || compute_rows(ys, ye, size)));
            }
        }
        let mut s = 0u64;
        let mut t = 0u64;
        for h in handles {
            let (ws, wt) = h.join().unwrap();
            s += ws;
            t += wt;
        }
        (s, t)
    });
    println!("in_set={} total_iters={}", in_set, total_iters);
}
