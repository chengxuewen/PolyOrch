use polyorch_config::{Config, ParallelSetting};

fn cfg(extra: &str) -> Result<Config, polyorch_config::ConfigError> {
    let base = r#"
[workspace]
name = "parallel-config-test"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"

[platform_sets.linux]
platforms = ["linux-x64"]

[env.dev]
provider = "system"

[exec.host]
provider = "host"
"#;
    Config::parse(&format!("{base}\n{extra}"))
}

#[test]
fn parallel_defaults_to_auto_and_parses_counts() {
    let c = cfg("").unwrap();
    assert_eq!(c.parallel.jobs, ParallelSetting::Auto);
    assert_eq!(c.parallel.workers, ParallelSetting::Auto);
    let c = cfg("[parallel]\njobs = 8\nworkers = 4\n").unwrap();
    assert_eq!(c.parallel.jobs, ParallelSetting::Fixed(8));
    assert_eq!(c.parallel.workers, ParallelSetting::Fixed(4));
    let c = cfg("[parallel]\njobs = \"auto\"\nworkers = \"auto\"\n").unwrap();
    assert_eq!(c.parallel.jobs, ParallelSetting::Auto);
    assert_eq!(c.parallel.workers, ParallelSetting::Auto);
}

#[test]
fn invalid_parallel_keys_and_values_are_rejected() {
    let err = cfg("[parallel]\nunknown = 1\n").unwrap_err();
    assert_eq!(err.code, "POLYORCH_CONFIG_UNKNOWN_KEY");
    let err = cfg("[parallel]\njobs = 0\n").unwrap_err();
    assert_eq!(err.code, "POLYORCH_CONFIG_INVALID_VALUE");
    let err = cfg("[parallel]\njobs = 257\n").unwrap_err();
    assert_eq!(err.code, "POLYORCH_CONFIG_INVALID_VALUE");
    let err = cfg("[parallel]\njobs = \"many\"\n").unwrap_err();
    assert_eq!(err.code, "POLYORCH_CONFIG_INVALID_VALUE");
    let err = cfg("[parallel]\nworkers = 4\njobs = 2\n").unwrap_err();
    assert_eq!(err.code, "POLYORCH_CONFIG_INVALID_VALUE");
}
