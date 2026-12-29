//! Deterministic graph/planner, typed needs edges, platform slices, and artifact plans.

use crate::diag::{Diagnostic, PolyError, Result};
use crate::digest::digest_bytes;
use crate::platform::is_canonical_platform;
use polyorch_config::{Config, ConfigError, SelectorKind, TaskKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanNode {
    /// Canonical node id: `target:<id>#<verb>` or `task:<id>`.
    pub id: String,
    /// Task kind (`native`, `copy`, `link`, `exec`, `group`).
    pub kind: String,
    pub selector: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verb: Option<String>,
    /// Canonical typed needs (`target:x#build`, `task:y`, `artifact:t/a`).
    pub needs: Vec<String>,
    /// Resolved node dependencies in this plan.
    pub dependencies: Vec<String>,
    /// Artifact refs directly required by this node.
    pub artifacts_needed: Vec<String>,
    pub skipped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactPlanEntry {
    pub id: String,
    /// Producer node id (`target:<target>#build`).
    pub producer: String,
    pub consumers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub selector: String,
    pub platform: String,
    pub nodes: Vec<PlanNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_digest: Option<String>,
    pub artifact_plan: Vec<ArtifactPlanEntry>,
}

impl Plan {
    pub fn active_nodes(&self) -> impl Iterator<Item = &PlanNode> {
        self.nodes.iter().filter(|node| !node.skipped)
    }

    pub fn skipped_nodes(&self) -> impl Iterator<Item = &PlanNode> {
        self.nodes.iter().filter(|node| node.skipped)
    }

    pub fn node(&self, id: &str) -> Option<&PlanNode> {
        self.nodes.iter().find(|node| node.id == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Explanation {
    pub selector: String,
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    pub nodes: Vec<PlanNode>,
    pub dependencies: Vec<String>,
    pub dependents: Vec<String>,
    pub artifact_plan: Vec<ArtifactPlanEntry>,
}

pub fn build_plan(config: &Config, platform: &str, selector: &str) -> Result<Plan> {
    config.validate_semantics().map_err(config_error)?;
    if !is_canonical_platform(platform) {
        return Err(PolyError::validation(
            Diagnostic::error(
                "POLYORCH_CONFIG_UNKNOWN_PLATFORM",
                format!("unknown platform id {platform:?}"),
            )
            .with_help(format!(
                "Choose one of: {}",
                crate::platform::CANONICAL_PLATFORMS.join(", ")
            )),
        ));
    }
    let resolved = config.resolve_selector(selector).map_err(config_error)?;

    let root_id = match resolved.kind {
        SelectorKind::Target => {
            let id = resolved
                .target
                .clone()
                .unwrap_or_else(|| resolved.id.clone());
            let verb = resolved.verb.clone().unwrap_or_else(|| "build".into());
            format!("target:{id}#{verb}")
        }
        SelectorKind::Task => format!("task:{}", resolved.id),
        SelectorKind::Artifact => {
            let target = resolved.target.clone().unwrap_or_default();
            format!("target:{target}#build")
        }
        SelectorKind::Bundle => {
            let verb = resolved.verb.clone().unwrap_or_else(|| "pack".into());
            format!("bundle:{}#{verb}", resolved.id)
        }
    };

    // Build closure over reachable nodes.
    let mut pending = VecDeque::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut raw_nodes: BTreeMap<String, PlanNode> = BTreeMap::new();
    pending.push_back(root_id.clone());
    while let Some(node_id) = pending.pop_front() {
        if !visited.insert(node_id.clone()) {
            continue;
        }
        let mut node = describe_node(config, &node_id)?;
        let mut dependencies = BTreeSet::new();
        let mut artifacts = BTreeSet::new();
        for need in &node.needs {
            if let Some(rest) = need.strip_prefix("artifact:") {
                artifacts.insert(need.clone());
                let producer_target = rest.split_once('/').map(|(t, _)| t).unwrap_or(rest);
                let producer = format!("target:{producer_target}#build");
                if !raw_nodes.contains_key(&producer) && producer != node_id {
                    // Producer must exist in config; config validation already checked,
                    // re-check against targets for explicit validation.
                    if !config.targets.contains_key(producer_target) {
                        return Err(unknown_ref(format!(
                            "artifact {need:?} references unknown target {producer_target:?}"
                        )));
                    }
                }
                dependencies.insert(producer.clone());
                pending.push_back(producer);
            } else if let Some(rest) = need.strip_prefix("target:") {
                let dep_target = rest.split_once('#').map(|(t, _)| t).unwrap_or(rest);
                let dep_verb = rest.split_once('#').map(|(_, v)| v).unwrap_or("build");
                let dep = format!("target:{dep_target}#{dep_verb}");
                dependencies.insert(dep.clone());
                pending.push_back(dep);
            } else if let Some(task_id) = need.strip_prefix("task:") {
                let dep = format!("task:{task_id}");
                dependencies.insert(dep.clone());
                pending.push_back(dep);
            } else {
                return Err(invalid_value(format!(
                    "node {node_id} has unsupported typed need {need:?}"
                )));
            }
        }
        node.dependencies = dependencies.into_iter().collect();
        node.artifacts_needed = artifacts.into_iter().collect();
        raw_nodes.insert(node_id, node);
    }

    // Platform applicability and skip propagation in topological order.
    let topo = topo_order(&raw_nodes)?;
    let mut skipped_map: BTreeMap<String, Option<String>> = BTreeMap::new();
    for id in &topo {
        let node = &raw_nodes[id];
        let applicable = node_is_applicable(config, node, platform)?;
        let skip_reason = if !applicable {
            Some(format!("not configured for platform {platform}"))
        } else {
            let mut blocked = None;
            for dep in &node.dependencies {
                if let Some(Some(reason)) = skipped_map.get(dep) {
                    blocked = Some(format!(
                        "dependency {dep} skipped on platform {platform}: {reason}"
                    ));
                    break;
                }
            }
            blocked
        };
        skipped_map.insert(id.clone(), skip_reason);
    }

    // Build artifact plan before consuming nodes, including the selected artifact.
    let mut artifact_consumers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if resolved.kind == SelectorKind::Artifact {
        let id = format!(
            "artifact:{}/{}",
            resolved.target.clone().unwrap_or_default(),
            resolved
                .artifact
                .clone()
                .unwrap_or_else(|| resolved.id.clone())
        );
        artifact_consumers.entry(id).or_default();
    }
    for (node_id, node) in &raw_nodes {
        for artifact in &node.artifacts_needed {
            artifact_consumers
                .entry(artifact.clone())
                .or_default()
                .insert(node_id.clone());
        }
    }
    let mut artifact_plan = Vec::new();
    for (id, consumers) in artifact_consumers {
        let Some(rest) = id.strip_prefix("artifact:") else {
            return Err(invalid_value(format!("invalid artifact id {id:?}")));
        };
        let (producer_target, artifact_id) = rest
            .split_once('/')
            .ok_or_else(|| invalid_value(format!("artifact need {id:?} has no artifact id")))?;
        if artifact_id.is_empty() {
            return Err(invalid_value(format!(
                "artifact need {id:?} has no artifact id"
            )));
        }
        let producer = format!("target:{producer_target}#build");
        if !raw_nodes.contains_key(&producer) {
            return Err(unknown_ref(format!(
                "artifact {id:?} producer {producer} is not in the selected plan"
            )));
        }
        // If a consumer is active, its producer must also be active (skip propagation
        // normally guarantees this; keep explicit check for handoff validation).
        for consumer in &consumers {
            if let Some(node) = raw_nodes.get(consumer) {
                if !node.skipped
                    && skipped_map.get(consumer).is_some_and(Option::is_none)
                    && skipped_map.get(&producer).is_some_and(Option::is_some)
                {
                    return Err(unknown_ref(format!(
                        "artifact {id:?} consumer {consumer} requires skipped producer {producer}"
                    )));
                }
            }
        }
        artifact_plan.push(ArtifactPlanEntry {
            id,
            producer,
            consumers: consumers.into_iter().collect(),
        });
    }

    let mut nodes = Vec::with_capacity(topo.len());
    for id in topo {
        let mut node = raw_nodes.remove(&id).expect("topo node exists");
        if let Some(reason) = skipped_map.remove(&id).flatten() {
            node.skipped = true;
            node.skip_reason = Some(reason);
        }
        nodes.push(node);
    }
    let digest = {
        let digest_input = serde_json::json!({
            "selector": selector,
            "platform": platform,
            "nodes": nodes,
            "artifactPlan": artifact_plan,
        });
        let bytes = serde_json::to_vec(&digest_input).map_err(|err| {
            PolyError::runtime(Diagnostic::error(
                "POLYORCH_INTERNAL_IO_ERROR",
                format!("failed to serialize plan for digest: {err}"),
            ))
        })?;
        Some(digest_bytes(&bytes))
    };
    Ok(Plan {
        selector: selector.to_string(),
        platform: platform.to_string(),
        nodes,
        plan_digest: digest,
        artifact_plan,
    })
}

fn describe_node(config: &Config, node_id: &str) -> Result<PlanNode> {
    if let Some(rest) = node_id.strip_prefix("target:") {
        let (target_id, verb) = rest.split_once('#').unwrap_or((rest, "build"));
        let target = config
            .targets
            .get(target_id)
            .ok_or_else(|| unknown_ref(format!("unknown target {target_id:?} in plan")))?;
        // clean is an independent inverse; target build needs never attach to clean.
        let needs = if verb == "clean" {
            Vec::new()
        } else {
            target.needs.clone()
        };
        return Ok(PlanNode {
            id: node_id.to_string(),
            kind: "native".into(),
            selector: node_id.to_string(),
            target: Some(target_id.to_string()),
            task: None,
            verb: Some(verb.to_string()),
            needs,
            dependencies: Vec::new(),
            artifacts_needed: Vec::new(),
            skipped: false,
            skip_reason: None,
        });
    }
    if let Some(rest) = node_id.strip_prefix("bundle:") {
        let (bundle_id, verb) = rest.split_once('#').unwrap_or((rest, "pack"));
        let bundle = config
            .bundles
            .get(bundle_id)
            .ok_or_else(|| unknown_ref(format!("unknown bundle {bundle_id:?} in plan")))?;
        let needs = bundle
            .members
            .iter()
            .map(|member| format!("target:{}#pack", member.target))
            .collect::<Vec<_>>();
        return Ok(PlanNode {
            id: node_id.to_string(),
            kind: "bundle".into(),
            selector: node_id.to_string(),
            target: None,
            task: None,
            verb: Some(verb.to_string()),
            needs,
            dependencies: Vec::new(),
            artifacts_needed: Vec::new(),
            skipped: false,
            skip_reason: None,
        });
    }
    if let Some(task_id) = node_id.strip_prefix("task:") {
        let task = config
            .tasks
            .get(task_id)
            .ok_or_else(|| unknown_ref(format!("unknown task {task_id:?} in plan")))?;
        let mut needs = task.needs.clone();
        if task.kind == TaskKind::Native {
            if let (Some(target), Some(verb)) = (&task.target, &task.verb) {
                let dep = format!("target:{target}#{verb}");
                if !needs.contains(&dep) {
                    needs.push(dep);
                }
            }
        }
        return Ok(PlanNode {
            id: node_id.to_string(),
            kind: task.kind.as_str().to_string(),
            selector: node_id.to_string(),
            target: task.target.clone(),
            task: Some(task_id.to_string()),
            verb: task.verb.clone(),
            needs,
            dependencies: Vec::new(),
            artifacts_needed: Vec::new(),
            skipped: false,
            skip_reason: None,
        });
    }
    Err(invalid_value(format!("unsupported node id {node_id:?}")))
}

fn node_is_applicable(config: &Config, node: &PlanNode, platform: &str) -> Result<bool> {
    // Task nodes (including native tasks that also carry a target) use the task filter;
    // target nodes use the target filter; defaults.platform_set applies when unspecified.
    let (inline, set) = if let Some(task_id) = &node.task {
        config
            .tasks
            .get(task_id)
            .map(|task| (task.platforms.clone(), task.platform_set.clone()))
            .unwrap_or_default()
    } else if let Some(target_id) = &node.target {
        config
            .targets
            .get(target_id)
            .map(|target| (target.platforms.clone(), target.platform_set.clone()))
            .unwrap_or_default()
    } else {
        (Vec::new(), None)
    };
    let set = set.or_else(|| config.defaults.platform_set.clone());
    let platforms: Option<Vec<String>> = if !inline.is_empty() {
        Some(inline)
    } else if let Some(set_id) = set {
        config
            .platform_sets
            .get(&set_id)
            .map(|set| set.platforms.clone())
    } else {
        None
    };
    Ok(match platforms {
        None => true,
        Some(list) => list.iter().any(|p| p == platform),
    })
}

fn topo_order(nodes: &BTreeMap<String, PlanNode>) -> Result<Vec<String>> {
    let mut indegree: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for id in nodes.keys() {
        indegree.insert(id.clone(), 0);
    }
    for (id, node) in nodes {
        for dep in &node.dependencies {
            if !nodes.contains_key(dep) {
                return Err(unknown_ref(format!(
                    "node {id} depends on missing node {dep}"
                )));
            }
            *indegree.get_mut(id).unwrap() += 1;
            dependents.entry(dep.clone()).or_default().push(id.clone());
        }
    }
    for list in dependents.values_mut() {
        list.sort();
        list.dedup();
    }
    let mut ready: BTreeSet<String> = indegree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(id, _)| id.clone())
        .collect();
    let mut ordered = Vec::with_capacity(nodes.len());
    while let Some(id) = ready.iter().next().cloned() {
        ready.remove(&id);
        ordered.push(id.clone());
        if let Some(deps) = dependents.get(&id) {
            for dependent in deps {
                let deg = indegree.get_mut(dependent).unwrap();
                *deg -= 1;
                if *deg == 0 {
                    ready.insert(dependent.clone());
                }
            }
        }
    }
    if ordered.len() != nodes.len() {
        return Err(PolyError::validation(Diagnostic::error(
            "POLYORCH_CONFIG_CYCLE",
            "configuration dependency graph contains a cycle",
        )));
    }
    Ok(ordered)
}

/// Reverse dependency query across the whole config graph.
pub fn dependents(config: &Config, selector: &str) -> Result<Vec<String>> {
    config.validate_semantics().map_err(config_error)?;
    let resolved = config.resolve_selector(selector).map_err(config_error)?;
    let all = build_all_nodes(config)?;
    match resolved.kind {
        SelectorKind::Artifact => {
            let target = resolved.target.clone().unwrap_or_default();
            let artifact_id = resolved
                .artifact
                .clone()
                .unwrap_or_else(|| resolved.id.clone());
            let artifact_ref = format!("artifact:{target}/{artifact_id}");
            let mut consumers = BTreeSet::new();
            for (id, node) in &all {
                if node.needs.iter().any(|n| n == &artifact_ref) {
                    consumers.insert(id.clone());
                }
            }
            // Include transitive dependents of direct consumers.
            let reverse = reverse_map(&all);
            let mut result = BTreeSet::new();
            for consumer in consumers {
                result.insert(consumer.clone());
                collect_reverse(&consumer, &reverse, &mut result);
            }
            Ok(result.into_iter().collect())
        }
        SelectorKind::Target => {
            let target = resolved
                .target
                .clone()
                .unwrap_or_else(|| resolved.id.clone());
            let verb = resolved.verb.clone().unwrap_or_else(|| "build".into());
            let node_id = format!("target:{target}#{verb}");
            if !all.contains_key(&node_id) {
                return Ok(Vec::new());
            }
            let reverse = reverse_map(&all);
            let mut result = BTreeSet::new();
            collect_reverse(&node_id, &reverse, &mut result);
            Ok(result.into_iter().collect())
        }
        SelectorKind::Task => {
            let node_id = format!("task:{}", resolved.id);
            if !all.contains_key(&node_id) {
                return Ok(Vec::new());
            }
            let reverse = reverse_map(&all);
            let mut result = BTreeSet::new();
            collect_reverse(&node_id, &reverse, &mut result);
            Ok(result.into_iter().collect())
        }
        SelectorKind::Bundle => Ok(Vec::new()),
    }
}

/// Explain the planned graph, dependencies, blocking/artifact handoffs, and dependents.
pub fn explain(config: &Config, platform: &str, selector: &str) -> Result<Explanation> {
    let plan = build_plan(config, platform, selector)?;
    let resolved = config.resolve_selector(selector).map_err(config_error)?;
    let root = match resolved.kind {
        SelectorKind::Target => {
            let id = resolved
                .target
                .clone()
                .unwrap_or_else(|| resolved.id.clone());
            let verb = resolved.verb.clone().unwrap_or_else(|| "build".into());
            Some(format!("target:{id}#{verb}"))
        }
        SelectorKind::Task => Some(format!("task:{}", resolved.id)),
        SelectorKind::Artifact => Some(format!(
            "target:{}#build",
            resolved.target.clone().unwrap_or_default()
        )),
        SelectorKind::Bundle => Some(format!(
            "bundle:{}#{}",
            resolved.id,
            resolved.verb.clone().unwrap_or_else(|| "pack".into())
        )),
    };
    let mut dependencies = BTreeSet::new();
    let mut queue: VecDeque<String> = root.iter().cloned().collect();
    while let Some(id) = queue.pop_front() {
        if let Some(node) = plan.node(&id) {
            for dep in &node.dependencies {
                if dependencies.insert(dep.clone()) {
                    queue.push_back(dep.clone());
                }
            }
        }
    }
    let artifact_plan = if resolved.kind == SelectorKind::Artifact {
        let target = resolved.target.clone().unwrap_or_default();
        let artifact = resolved
            .artifact
            .clone()
            .unwrap_or_else(|| resolved.id.clone());
        let wanted = format!("artifact:{target}/{artifact}");
        plan.artifact_plan
            .iter()
            .filter(|entry| entry.id == wanted)
            .cloned()
            .collect()
    } else {
        plan.artifact_plan.clone()
    };
    Ok(Explanation {
        selector: selector.to_string(),
        platform: platform.to_string(),
        root,
        nodes: plan.nodes,
        dependencies: dependencies.into_iter().collect(),
        dependents: dependents(config, selector)?,
        artifact_plan,
    })
}

fn build_all_nodes(config: &Config) -> Result<BTreeMap<String, PlanNode>> {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for id in config.targets.keys() {
        ids.insert(format!("target:{id}#build"));
    }
    for task in config.tasks.values() {
        for need in task.needs() {
            if let Some(node_id) = need_node_id(need) {
                ids.insert(node_id);
            }
        }
    }
    for target in config.targets.values() {
        for need in &target.needs {
            if let Some(node_id) = need_node_id(need) {
                ids.insert(node_id);
            }
        }
    }
    for (id, task) in &config.tasks {
        ids.insert(format!("task:{id}"));
        if task.kind == TaskKind::Native {
            if let (Some(target), Some(verb)) = (&task.target, &task.verb) {
                ids.insert(format!("target:{target}#{verb}"));
            }
        }
    }
    let mut nodes = BTreeMap::new();
    for id in ids {
        let mut node = describe_node(config, &id)?;
        let mut dependencies = BTreeSet::new();
        for need in &node.needs {
            if let Some(dep) = need_node_id(need) {
                dependencies.insert(dep);
            }
        }
        node.dependencies = dependencies.into_iter().collect();
        nodes.insert(id, node);
    }
    Ok(nodes)
}

fn need_node_id(need: &str) -> Option<String> {
    if let Some(rest) = need.strip_prefix("artifact:") {
        let target = rest.split_once('/').map(|(t, _)| t).unwrap_or(rest);
        Some(format!("target:{target}#build"))
    } else if let Some(rest) = need.strip_prefix("target:") {
        let (target, verb) = rest.split_once('#').unwrap_or((rest, "build"));
        Some(format!("target:{target}#{verb}"))
    } else {
        need.strip_prefix("task:")
            .map(|task| format!("task:{task}"))
    }
}

fn reverse_map(nodes: &BTreeMap<String, PlanNode>) -> BTreeMap<String, Vec<String>> {
    let mut reverse: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, node) in nodes {
        for dep in &node.dependencies {
            reverse.entry(dep.clone()).or_default().push(id.clone());
        }
    }
    for list in reverse.values_mut() {
        list.sort();
        list.dedup();
    }
    reverse
}

fn collect_reverse(
    node: &str,
    reverse: &BTreeMap<String, Vec<String>>,
    out: &mut BTreeSet<String>,
) {
    let mut queue = VecDeque::new();
    queue.push_back(node.to_string());
    while let Some(current) = queue.pop_front() {
        if let Some(parents) = reverse.get(&current) {
            for parent in parents {
                if out.insert(parent.clone()) {
                    queue.push_back(parent.clone());
                }
            }
        }
    }
}

fn config_error(err: ConfigError) -> PolyError {
    PolyError::validation(Diagnostic::error(err.code, err.message))
}

fn invalid_value(message: String) -> PolyError {
    PolyError::validation(Diagnostic::error("POLYORCH_CONFIG_INVALID_VALUE", message))
}

fn unknown_ref(message: String) -> PolyError {
    PolyError::validation(Diagnostic::error("POLYORCH_CONFIG_UNKNOWN_REF", message))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINI: &str = r#"
[workspace]
name = "acme"
schema = 1
polyorch = ">=0.1,<0.2"

[defaults]
env = "dev"
exec = "host"
platform_set = "linux"

[platform_sets.linux]
platforms = ["linux-x64"]

[platform_sets.mac]
platforms = ["macos-arm64"]

[env.dev]
provider = "pixi"

[exec.host]
provider = "host"

[targets.cpp_core]
adapter = "cmake"
manifest = "native/CMakePresets.json"

[targets.host]
adapter = "cargo"
manifest = "crates/host/Cargo.toml"
needs = ["target:cpp_core", "artifact:cpp_core/lib/libcore.a"]

[targets.mac_only]
adapter = "cargo"
manifest = "crates/mac/Cargo.toml"
platform_set = "mac"

[tasks.gen]
kind = "exec"
command = ["echo", "hi"]
needs = ["target:cpp_core#test"]

[tasks.copy_assets]
kind = "copy"
from = ["dist/"]
to = "out/www/"

[tasks.group_all]
kind = "group"
needs = ["target:host#build", "task:gen", "task:copy_assets"]

[tasks.mac_task]
kind = "exec"
command = ["echo", "mac"]
platforms = ["macos-arm64"]

[targets.mac_only_dep]
adapter = "cargo"
manifest = "crates/macdep/Cargo.toml"
platform_set = "mac"
needs = ["target:cpp_core"]

[targets.mac_consumer]
adapter = "cargo"
manifest = "crates/macconsumer/Cargo.toml"
platform_set = "mac"
needs = ["task:gen"]
"#;

    fn config() -> Config {
        Config::parse(MINI).unwrap()
    }

    #[test]
    fn deterministic_topological_lexicographic_order() {
        let config = config();
        let plan = build_plan(&config, "linux-x64", "task:group_all").unwrap();
        let ids: Vec<&str> = plan.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "target:cpp_core#build",
                "target:cpp_core#test",
                "target:host#build",
                "task:copy_assets",
                "task:gen",
                "task:group_all",
            ]
        );
        // Build again and confirm exact equality and digest stability.
        let plan2 = build_plan(&config, "linux-x64", "task:group_all").unwrap();
        assert_eq!(plan, plan2);
        assert!(plan.plan_digest.as_deref().unwrap().starts_with("sha256:"));
        let host = plan.node("target:host#build").unwrap();
        assert!(host
            .dependencies
            .contains(&"target:cpp_core#build".to_string()));
        assert!(plan
            .node("task:gen")
            .unwrap()
            .dependencies
            .contains(&"target:cpp_core#test".to_string()));
        assert!(plan
            .node("task:group_all")
            .unwrap()
            .dependencies
            .contains(&"task:gen".to_string()));
    }

    #[test]
    fn native_task_links_target_verb_deterministically() {
        let source = format!(
            "{MINI}\n[tasks.native_host]\nkind = \"native\"\ntarget = \"host\"\nverb = \"test\"\n"
        );
        let config = Config::parse(&source).unwrap();
        let plan = build_plan(&config, "linux-x64", "task:native_host").unwrap();
        let task = plan.node("task:native_host").unwrap();
        assert_eq!(task.kind, "native");
        assert_eq!(task.target.as_deref(), Some("host"));
        assert_eq!(task.verb.as_deref(), Some("test"));
        assert!(task.dependencies.contains(&"target:host#test".to_string()));
        assert!(plan.node("target:host#test").is_some());
        let plan2 = build_plan(&config, "linux-x64", "task:native_host").unwrap();
        assert_eq!(plan, plan2);
        let deps = dependents(&config, "target:host#test").unwrap();
        assert!(deps.contains(&"task:native_host".to_string()));
    }

    #[test]
    fn clean_action_ignores_target_build_needs() {
        let config = config();
        let clean = build_plan(&config, "linux-x64", "target:host#clean").unwrap();
        assert_eq!(clean.nodes.len(), 1);
        let node = clean.node("target:host#clean").unwrap();
        assert!(node.needs.is_empty());
        assert!(node.dependencies.is_empty());
        let build = build_plan(&config, "linux-x64", "target:host#build").unwrap();
        let node = build.node("target:host#build").unwrap();
        assert!(node
            .dependencies
            .contains(&"target:cpp_core#build".to_string()));
        assert!(node.needs.iter().any(|need| need == "target:cpp_core"));
    }

    #[test]
    fn platform_filter_skips_inapplicable_nodes_and_dependents() {
        let config = config();
        let mac_plan = build_plan(&config, "macos-arm64", "target:mac_consumer").unwrap();
        let gen = mac_plan.node("task:gen").unwrap();
        assert!(gen.skipped);
        assert!(mac_plan.node("target:mac_consumer#build").unwrap().skipped);
        let linux_plan = build_plan(&config, "linux-x64", "task:group_all").unwrap();
        assert!(!linux_plan.node("target:host#build").unwrap().skipped);
        let mac_task_plan = build_plan(&config, "linux-x64", "task:mac_task").unwrap();
        assert!(mac_task_plan.node("task:mac_task").unwrap().skipped);
        assert_eq!(mac_task_plan.active_nodes().count(), 0);
        let unknown = build_plan(&config, "solaris-x64", "target:host").unwrap_err();
        assert_eq!(unknown.code(), "POLYORCH_CONFIG_UNKNOWN_PLATFORM");
    }

    #[test]
    fn artifact_handoff_plan_and_queries() {
        let config = config();
        let plan = build_plan(&config, "linux-x64", "target:host").unwrap();
        assert_eq!(plan.artifact_plan.len(), 1);
        let entry = &plan.artifact_plan[0];
        assert_eq!(entry.id, "artifact:cpp_core/lib/libcore.a");
        assert_eq!(entry.producer, "target:cpp_core#build");
        assert_eq!(entry.consumers, vec!["target:host#build".to_string()]);
        let artifact_plan =
            build_plan(&config, "linux-x64", "artifact:cpp_core/lib/libcore.a").unwrap();
        assert_eq!(artifact_plan.nodes.len(), 1);
        assert_eq!(artifact_plan.nodes[0].id, "target:cpp_core#build");
        assert_eq!(
            artifact_plan.artifact_plan[0].id,
            "artifact:cpp_core/lib/libcore.a"
        );

        let deps = dependents(&config, "target:cpp_core").unwrap();
        assert!(deps.contains(&"target:host#build".to_string()));
        assert!(deps.contains(&"task:group_all".to_string()));
        let test_deps = dependents(&config, "target:cpp_core#test").unwrap();
        assert!(test_deps.contains(&"task:gen".to_string()));
        assert!(test_deps.contains(&"task:group_all".to_string()));
        let artifact_deps = dependents(&config, "artifact:cpp_core/lib/libcore.a").unwrap();
        assert_eq!(
            artifact_deps,
            vec![
                "target:host#build".to_string(),
                "task:group_all".to_string()
            ]
        );
        let explanation = explain(&config, "linux-x64", "target:host").unwrap();
        assert_eq!(explanation.root.as_deref(), Some("target:host#build"));
        assert!(explanation
            .dependencies
            .contains(&"target:cpp_core#build".to_string()));
        assert_eq!(explanation.artifact_plan.len(), 1);
    }

    #[test]
    fn artifact_producer_must_exist_and_cycles_are_rejected() {
        let bad_artifact = r#"
[workspace]
name = "a"
schema = 1
polyorch = ">=0.1,<0.2"
[defaults]
env = "e"
exec = "h"
[env.e]
provider = "system"
[exec.h]
provider = "host"
[targets.a]
adapter = "cargo"
manifest = "Cargo.toml"
needs = ["artifact:missing/x"]
"#;
        let err = Config::parse(bad_artifact).unwrap_err();
        assert_eq!(err.code, "POLYORCH_CONFIG_UNKNOWN_REF");
        let cycle = r#"
[workspace]
name = "a"
schema = 1
polyorch = ">=0.1,<0.2"
[defaults]
env = "e"
exec = "h"
[env.e]
provider = "system"
[exec.h]
provider = "host"
[targets.a]
adapter = "cargo"
manifest = "Cargo.toml"
needs = ["target:b"]
[targets.b]
adapter = "cargo"
manifest = "Cargo.toml"
needs = ["target:a"]
"#;
        // Config validates cycles already.
        assert_eq!(
            Config::parse(cycle).unwrap_err().code,
            "POLYORCH_CONFIG_CYCLE"
        );
    }
}
