use std::env;

fn main() {
    let limit = env::args()
        .nth(1)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(20_000_000);
    let mut is_prime = vec![1u8; limit + 1];
    is_prime[0] = 0;
    is_prime[1] = 0;
    let mut i = 2;
    while i * i <= limit {
        if is_prime[i] == 1 {
            let mut j = i * i;
            while j <= limit {
                is_prime[j] = 0;
                j += i;
            }
        }
        i += 1;
    }
    let mut count = 0u64;
    let mut sum = 0u64;
    for p in 2..=limit {
        if is_prime[p] == 1 {
            count += 1;
            sum += p as u64;
        }
    }
    println!("count={} sum={}", count, sum);
}
