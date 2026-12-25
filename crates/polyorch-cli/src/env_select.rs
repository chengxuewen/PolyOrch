//! D82 `--env <binding-id>` override, active environment selection, and binding resolution.

use std::collections::BTreeSet;

use polyorch_config::{Config, ConfigError, Target, Task};
use polyorch_core::diag::PolyError;
use polyorch_core::graph::Plan;

use crate::{config_err, usage_err};

pub(crate) fn validate_env_override(
    config: &Config,
    override_id: Option<&str>,
) -> Result<Option<String>, PolyError> {
    let Some(id) = override_id else {
        return Ok(None);
    };
    if !config.env.contains_key(id) {
        return Err(usage_err(format!(
            "--env references unknown env binding `{id}`"
        )));
    }
    Ok(Some(id.to_string()))
}

pub(crate) fn validate_toolchain_override(
    config: &Config,
    override_id: Option<&str>,
) -> Result<Option<String>, PolyError> {
    let Some(id) = override_id else {
        return Ok(None);
    };
    if !config.env.contains_key(id) {
        return Err(config_err(ConfigError {
            code: "POLYORCH_CONFIG_UNKNOWN_ENV_BINDING".to_string(),
            message: format!("--toolchain references unknown env binding `{id}`"),
        }));
    }
    Ok(Some(id.to_string()))
}

pub(crate) fn resolve_target_env(
    config: &Config,
    target: &Target,
    override_id: Option<&str>,
) -> Result<String, PolyError> {
    if let Some(id) = validate_env_override(config, override_id)? {
        return Ok(id);
    }
    config
        .resolve_target_bindings(target)
        .map(|(env, _, _)| env)
        .map_err(config_err)
}

pub(crate) fn resolve_task_env(
    config: &Config,
    task: &Task,
    override_id: Option<&str>,
) -> Result<String, PolyError> {
    if let Some(id) = validate_env_override(config, override_id)? {
        return Ok(id);
    }
    config
        .resolve_task_bindings(task)
        .map(|(env, _, _)| env)
        .map_err(config_err)
}

pub(crate) fn active_dep_ids(config: &Config, plan: &Plan) -> Result<BTreeSet<String>, PolyError> {
    let mut ids = BTreeSet::new();
    for node in &plan.nodes {
        if node.skipped {
            continue;
        }
        if let Some(target_id) = &node.target {
            if let Some(target) = config.targets.get(target_id) {
                if let Some(dep_id) = config
                    .resolve_target_bindings(target)
                    .map_err(config_err)?
                    .2
                {
                    ids.insert(dep_id);
                }
            }
        }
        if let Some(task_id) = &node.task {
            if let Some(task) = config.tasks.get(task_id) {
                if let Some(dep_id) = config.resolve_task_bindings(task).map_err(config_err)?.2 {
                    ids.insert(dep_id);
                }
            }
        }
    }
    Ok(ids)
}

pub(crate) fn active_env_ids(
    config: &Config,
    plan: &Plan,
    override_id: Option<&str>,
    toolchain_override: Option<&str>,
) -> Result<BTreeSet<String>, PolyError> {
    validate_toolchain_override(config, toolchain_override)?;
    let active_deps = active_dep_ids(config, plan)?;
    let mut ids = if let Some(id) = validate_env_override(config, override_id)? {
        BTreeSet::from([id])
    } else {
        let mut ids = BTreeSet::new();
        for node in &plan.nodes {
            if node.skipped {
                continue;
            }
            if let Some(target_id) = &node.target {
                if let Some(target) = config.targets.get(target_id) {
                    ids.insert(resolve_target_env(config, target, None)?);
                }
            }
            if let Some(task_id) = &node.task {
                if let Some(task) = config.tasks.get(task_id) {
                    ids.insert(resolve_task_env(config, task, None)?);
                }
            }
        }
        ids
    };
    for dep_id in active_deps {
        if let Some(id) = config
            .resolve_dep_toolchain(&dep_id, toolchain_override)
            .map_err(config_err)?
        {
            ids.insert(id);
        }
    }
    Ok(ids)
}
