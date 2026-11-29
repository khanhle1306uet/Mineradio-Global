use crate::js;
use crate::port::helpers::{field, is_plain_object, make_obj, str_or_empty};
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static RE_IDENTIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$").expect("valid identifier regex"));
static RE_NON_APP_VER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^A-Za-z0-9._-]+").expect("valid app version regex"));
static RE_CUEFIELD_PUBLIC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^cuefield-.*\.js$").expect("valid public cuefield regex"));

fn identifier(
    name: &str,
    value: Option<&str>,
    fallback: &str,
    max_length: usize,
) -> Result<String, String> {
    let raw = match value {
        Some(v) if !v.is_empty() => v,
        _ => fallback,
    };
    let text = raw.trim();
    if text.is_empty() || text.encode_utf16().count() > max_length || !RE_IDENTIFIER.is_match(text)
    {
        return Err(format!("INVALID_CUEFIELD_VERSION_IDENTIFIER:{name}"));
    }
    Ok(text.to_string())
}

fn add_tree(directory: &Path, files: &mut Vec<PathBuf>) {
    if !directory.exists() {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut list: Vec<_> = entries.filter_map(Result::ok).collect();
    list.sort_by_key(|a| a.file_name());
    for entry in list {
        let path = entry.path();
        if path.is_dir() {
            add_tree(&path, files);
        } else if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("js") {
            files.push(path);
        }
    }
}

fn normalize_node_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    #[cfg(windows)]
    {
        s.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        s.into_owned()
    }
}

fn resolve_node_path(root: &str) -> PathBuf {
    let p = Path::new(root);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(p)
    }
}

pub fn cuefield_source_files_list(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    add_tree(&root.join("cuefield"), &mut files);
    let server = root.join("server.js");
    if server.is_file() {
        files.push(server);
    }
    let public_dir = root.join("public");
    let index = public_dir.join("index.html");
    if index.is_file() {
        files.push(index);
    }
    if public_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&public_dir)
    {
        let mut matched: Vec<_> = entries
            .filter_map(Result::ok)
            .filter(|e| {
                e.path().is_file()
                    && e.file_name()
                        .to_str()
                        .is_some_and(|n| RE_CUEFIELD_PUBLIC.is_match(n))
            })
            .collect();
        matched.sort_by_key(|a| a.file_name());
        for e in matched {
            files.push(e.path());
        }
    }
    let set: BTreeSet<String> = files.into_iter().map(|p| normalize_node_path(&p)).collect();
    set.into_iter().map(PathBuf::from).collect()
}

pub fn cuefield_source_files(root: &Value) -> Result<Value, String> {
    let Some(root_str) = root.as_str() else {
        return Err("TypeError: The \"path\" argument must be of type string".to_string());
    };
    let list = cuefield_source_files_list(Path::new(root_str));
    Ok(Value::Array(
        list.into_iter()
            .map(|p| Value::String(normalize_node_path(&p)))
            .collect(),
    ))
}

fn source_fingerprint(root: &Path) -> String {
    let mut hasher = Sha256::new();
    for file in cuefield_source_files_list(root) {
        let rel = file.strip_prefix(root).unwrap_or(&file);
        let rel_posix = rel.to_string_lossy().replace('\\', "/");
        hasher.update(rel_posix.as_bytes());
        hasher.update(b"\0");
        if let Ok(bytes) = fs::read(&file) {
            hasher.update(&bytes);
        }
        hasher.update(b"\0");
    }
    let digest = hex::encode(hasher.finalize());
    digest[..16].to_string()
}

fn variant_build_sha(base_sha: &str, variant_id: &str) -> String {
    if variant_id == "current" {
        return base_sha.to_string();
    }
    let mut hasher = Sha256::new();
    hasher.update(base_sha.as_bytes());
    hasher.update(b"\0");
    hasher.update(variant_id.as_bytes());
    let digest = hex::encode(hasher.finalize());
    digest[..16].to_string()
}

fn env_lookup(env_val: &Value, key: &str) -> Option<String> {
    if is_plain_object(env_val) {
        let v = env_val.get(key)?;
        if v.is_null() || js::is_undefined(v) {
            None
        } else {
            Some(str_or_empty(v))
        }
    } else {
        std::env::var(key).ok()
    }
}

pub fn build_cuefield_version(arg0: Option<&Value>) -> Result<Value, String> {
    let opts = match arg0 {
        None => {
            return Err(
                "TypeError: Cannot destructure property 'root' of 'undefined' as it is null."
                    .to_string(),
            );
        }
        Some(v) if v.is_null() => {
            return Err(
                "TypeError: Cannot destructure property 'root' of 'undefined' as it is null."
                    .to_string(),
            );
        }
        Some(v) if js::is_undefined(v) => Value::Object(serde_json::Map::new()),
        Some(v) => v.clone(),
    };

    let root_val = field(&opts, "root");
    let source_root = if root_val.is_null()
        || js::is_undefined(root_val)
        || root_val.as_str() == Some("")
        || root_val == &Value::Bool(false)
        || root_val == &Value::from(0)
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
    } else if let Some(s) = root_val.as_str() {
        resolve_node_path(s)
    } else {
        return Err("TypeError: The \"path\" argument must be of type string".to_string());
    };

    let env_val = field(&opts, "env");
    if env_val.is_null() {
        return Err("TypeError: Cannot read properties of null".to_string());
    }

    let get_env = |k: &str| env_lookup(env_val, k);
    let variant_id = identifier(
        "variantId",
        get_env("CUEFIELD_VARIANT_ID").as_deref(),
        "current",
        48,
    )?;
    let configured_sha = match get_env("CUEFIELD_BUILD_SHA") {
        Some(s) if !s.is_empty() => identifier("buildSha", Some(&s), "", 40)?,
        _ => source_fingerprint(&source_root),
    };
    let app_ver_val = field(&opts, "appVersion");
    let app_ver_raw = if app_ver_val.is_null()
        || js::is_undefined(app_ver_val)
        || app_ver_val == &Value::Bool(false)
        || app_ver_val == &Value::from(0)
        || app_ver_val.as_str() == Some("")
    {
        "unknown".to_string()
    } else {
        str_or_empty(app_ver_val)
    };
    let normalized_app_version = RE_NON_APP_VER.replace_all(&app_ver_raw, "-").into_owned();

    let planner_version = identifier(
        "plannerVersion",
        get_env("CUEFIELD_PLANNER_VERSION").as_deref(),
        "cuefield-planner-v1",
        48,
    )?;
    let runtime_fallback = format!("mineradio-{normalized_app_version}");
    let runtime_version = identifier(
        "runtimeVersion",
        get_env("CUEFIELD_RUNTIME_VERSION").as_deref(),
        &runtime_fallback,
        48,
    )?;
    let capability_level = identifier(
        "capabilityLevel",
        get_env("CUEFIELD_CAPABILITY_LEVEL").as_deref(),
        "whole-track-baseline",
        40,
    )?;
    let stem_analyzer = match get_env("CUEFIELD_STEM_ANALYZER") {
        Some(s) if !s.is_empty() => identifier("stemAnalyzer", Some(&s), "", 40)?,
        _ => String::new(),
    };
    let stem_model_version = match get_env("CUEFIELD_STEM_MODEL_VERSION") {
        Some(s) if !s.is_empty() => identifier("stemModelVersion", Some(&s), "", 64)?,
        _ => String::new(),
    };
    let audition_cohort = identifier(
        "auditionCohort",
        get_env("CUEFIELD_AUDITION_COHORT").as_deref(),
        "live",
        48,
    )?;

    Ok(make_obj(vec![
        (
            "buildSha",
            Value::String(variant_build_sha(&configured_sha, &variant_id)),
        ),
        ("plannerVersion", Value::String(planner_version)),
        ("runtimeVersion", Value::String(runtime_version)),
        ("capabilityLevel", Value::String(capability_level)),
        ("stemAnalyzer", Value::String(stem_analyzer)),
        ("stemModelVersion", Value::String(stem_model_version)),
        ("auditionCohort", Value::String(audition_cohort)),
        ("variantId", Value::String(variant_id)),
    ]))
}
