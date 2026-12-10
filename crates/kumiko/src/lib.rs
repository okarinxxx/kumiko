#[cfg(test)]
mod tests {
    #[test]
    fn workspace_builds_and_runs_tests() {
        assert_eq!(2 + 2, 4);
    }
}

#[cfg(any())]
fn f() {
    unsafe {}
}
