//! The README example loads as a peekbox config.

#[test]
fn readme_example_parses() {
    let readme = include_str!("../../../README.md");
    let toml = toml_example(readme);
    let mut config = peekbox::Config::from_toml(toml).expect("config");
    assert_eq!(
        config.cert_file(),
        std::path::Path::new("/etc/peekbox/cert.pem")
    );
    assert!(config.take_store().is_some());
}

fn toml_example(readme: &str) -> &str {
    const START: &str = "```toml\n";
    let start = readme.find(START).expect("toml start");
    let body = &readme[start + START.len()..];
    let end = body.find("\n```").expect("toml end");
    &body[..end]
}
