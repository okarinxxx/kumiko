/// 和が target になる部分集合の数。和が target を越えたら、残りを見ずに枝を刈る。
pub fn count(v: &[u64], target: u64) -> u64 {
    fn go(v: &[u64], i: usize, sum: u64, target: u64) -> u64 {
        if sum > target {
            return 0;
        }
        if i == v.len() {
            return u64::from(sum == target);
        }
        go(v, i + 1, sum + v[i], target) + go(v, i + 1, sum, target)
    }
    go(v, 0, 0, target)
}

/// フィボナッチ数。一度求めた項は表から引く。
pub fn fib(n: usize) -> u64 {
    fn go(n: usize, memo: &mut [u64]) -> u64 {
        if n < 2 {
            return n as u64;
        }
        if memo[n] != 0 {
            return memo[n];
        }
        let value = go(n - 1, memo) + go(n - 2, memo);
        memo[n] = value;
        value
    }
    go(n, &mut vec![0; n + 1])
}

/// n 回、2 を足す。止まるのは `i` が増えるから (増えなくなると終わらない)。
pub fn steps(n: u64) -> u64 {
    let mut i = 0;
    let mut total = 0;
    while i < n {
        total += 2;
        i += 1;
    }
    total
}
