//! The Rust port of `cuefield/`.

#![forbid(unsafe_code)]

pub mod adapter_mineradio;
pub mod boundary_evidence;
pub mod bridge_planner;
pub mod cue_profile;
pub mod feedback_log;
pub mod helpers;
pub mod lrc_anchors;
pub mod lyric_link;
pub mod mineradio_bridge;
pub mod musical_profile;
pub mod pinned;
pub mod planner_contracts;
pub mod recipe_planner;
pub mod section_candidates;
pub mod shadow_diagnostics;
pub mod structure_map;
pub mod transition_artifact;
pub mod transition_evaluator;
pub mod transition_router;
pub mod transition_window_planner;
pub mod utf16;
pub mod version;

use crate::js;
use serde_json::Value;

fn opt_val(opt: Option<Value>) -> Value {
    opt.unwrap_or_else(js::undefined)
}

fn require_not_null(v: &Value, prop: &str) -> Result<(), String> {
    if v.is_null() || js::is_undefined(v) {
        Err(format!(
            "TypeError: Cannot read properties of null (reading '{prop}')"
        ))
    } else {
        Ok(())
    }
}

fn default_obj_check(v: &Value, prop: &str) -> Result<Value, String> {
    if js::is_undefined(v) {
        Ok(Value::Object(serde_json::Map::new()))
    } else if v.is_null() {
        Err(format!(
            "TypeError: Cannot read properties of null (reading '{prop}')"
        ))
    } else {
        Ok(v.clone())
    }
}

/// Port of `normalizeMineradioBeatMap` (`cuefield/adapter-mineradio.js:117`).
pub fn normalize_mineradio_beat_map(
    track: Value,
    map: Value,
    extra: Value,
) -> Result<Value, String> {
    let extra = default_obj_check(&extra, "camelot")?;
    Ok(adapter_mineradio::normalize_mineradio_beat_map(
        &track, &map, &extra,
    ))
}

/// Port of `evaluateCadenceBoundary` (`cuefield/boundary-evidence.js:37`).
pub fn evaluate_cadence_boundary(evidence: Value, context: Value) -> Result<Value, String> {
    let evidence = default_obj_check(&evidence, "confidence")?;
    let context = default_obj_check(&context, "energy")?;
    Ok(boundary_evidence::evaluate_cadence_boundary(
        &evidence, &context,
    ))
}

/// Port of `chooseEndCrossfadeDuration` (`cuefield/boundary-evidence.js:87`).
pub fn choose_end_crossfade_duration(options: Value) -> Result<Value, String> {
    let options = default_obj_check(&options, "fromAvailable")?;
    Ok(boundary_evidence::choose_end_crossfade_duration(&options))
}

/// Port of `planBridge` (`cuefield/bridge-planner.js:137`).
pub fn plan_bridge(opts: Value) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "fromAnalysis")?;
    Ok(bridge_planner::plan_bridge(&opts))
}

/// Port of `trustedClimax` (`cuefield/bridge-planner.js:30`).
pub fn trusted_climax(analysis: Value) -> Result<Value, String> {
    Ok(bridge_planner::trusted_climax(&analysis))
}

/// Port of `buildCueProfile` (`cuefield/cue-profile.js:169`).
pub fn build_cue_profile(input: Value) -> Result<Value, String> {
    let input = default_obj_check(&input, "map")?;
    Ok(cue_profile::build_cue_profile(&input))
}

/// Port of `toNumber` (`cuefield/cue-profile.js:3`).
pub fn to_number(value: Value, fallback: Option<f64>) -> Result<Value, String> {
    Ok(js::number(helpers::to_number(
        &value,
        fallback.unwrap_or(0.0),
    )))
}

/// Port of `round` (`cuefield/cue-profile.js:8`).
pub fn round(value: Value, digits: Option<f64>) -> Result<Value, String> {
    Ok(cue_profile::round_cue(&value, digits))
}

/// Port of `appendCuefieldFeedback` (`cuefield/feedback-log.js:389`).
pub fn append_cuefield_feedback(
    file_path: Value,
    input: Option<Value>,
    now: Option<Value>,
) -> Result<Value, String> {
    feedback_log::append_cuefield_feedback(&file_path, &opt_val(input), now.as_ref())
}

/// Port of `buildCuefieldFeedbackRecord` (`cuefield/feedback-log.js:377`).
pub fn build_cuefield_feedback_record(
    input: Option<Value>,
    now: Option<Value>,
) -> Result<Value, String> {
    feedback_log::build_cuefield_feedback_record(&opt_val(input), now.as_ref())
}

/// Port of `compactPair` (`cuefield/feedback-log.js:125`).
pub fn compact_pair(pair: Value) -> Result<Value, String> {
    let pair = default_obj_check(&pair, "fromKey")?;
    Ok(feedback_log::compact_pair(&pair))
}

/// Port of `compactLocalMusical` (`cuefield/feedback-log.js:243`).
pub fn compact_local_musical(transition: Value) -> Result<Value, String> {
    let transition = default_obj_check(&transition, "localMusical")?;
    Ok(feedback_log::compact_local_musical(&transition))
}

/// Port of `compactString` (`cuefield/feedback-log.js:14`).
pub fn compact_string(value: Value, max_length: Option<f64>) -> Result<Value, String> {
    Ok(feedback_log::compact_string(&value, max_length))
}

/// Port of `compactVersion` (`cuefield/feedback-log.js:19`).
pub fn compact_version(version: Option<Value>) -> Result<Value, String> {
    Ok(feedback_log::compact_version(&opt_val(version)))
}

/// Port of `feedbackCohort` (`cuefield/feedback-log.js:362`).
pub fn feedback_cohort(record: Value) -> Result<Value, String> {
    Ok(feedback_log::feedback_cohort(&record))
}

/// Port of `readCuefieldFeedbackStats` (`cuefield/feedback-log.js:396`).
pub fn read_cuefield_feedback_stats(file_path: Value) -> Result<Value, String> {
    feedback_log::read_cuefield_feedback_stats(&file_path)
}

/// Port of `sanitizeShadowDiagnostics` (`cuefield/feedback-log.js:193`).
pub fn sanitize_shadow_diagnostics(value: Value) -> Result<Value, String> {
    Ok(feedback_log::sanitize_shadow_diagnostics(&value))
}

/// Port of `compactTransition` (`cuefield/feedback-log.js:281`).
pub fn compact_transition(transition: Value) -> Result<Value, String> {
    let transition = default_obj_check(&transition, "structure")?;
    Ok(feedback_log::compact_transition(&transition))
}

/// Port of `findHookEntry` (`cuefield/lrc-anchors.js:102`).
pub fn find_hook_entry(lines: Value, opts: Value) -> Result<Value, String> {
    lrc_anchors::find_hook_entry(&lines, &opts)
}

/// Port of `findOutgoingPhrase` (`cuefield/lrc-anchors.js:111`).
pub fn find_outgoing_phrase(lines: Value, opts: Value) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "before")?;
    lrc_anchors::find_outgoing_phrase(&lines, &opts)
}

/// Port of `findSectionEntries` (`cuefield/lrc-anchors.js:50`).
pub fn find_section_entries(lines: Value, opts: Value) -> Result<Value, String> {
    lrc_anchors::find_section_entries(&lines, &opts)
}

/// Port of `findSectionEntry` (`cuefield/lrc-anchors.js:45`).
pub fn find_section_entry(lines: Value, opts: Value) -> Result<Value, String> {
    lrc_anchors::find_section_entry(&lines, &opts)
}

/// Port of `normalizeText` (`cuefield/lrc-anchors.js:11`).
pub fn normalize_text(text: Value) -> Result<Value, String> {
    Ok(lrc_anchors::normalize_text(&text))
}

/// Port of `parseLrc` (`cuefield/lrc-anchors.js:19`).
pub fn parse_lrc(text: Value) -> Result<Value, String> {
    Ok(lrc_anchors::parse_lrc(&text))
}

/// Port of `scoreLyricLink` (`cuefield/lyric-link.js:70`).
pub fn score_lyric_link(opts: Value) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "exitTime")?;
    Ok(lyric_link::score_lyric_link(&opts))
}

/// Port of `buildLiveTailEvidence` (`cuefield/mineradio-bridge.js:138`).
pub fn build_live_tail_evidence(from_entry: Value, to_entry: Value) -> Result<Value, String> {
    Ok(mineradio_bridge::build_live_tail_evidence(
        &from_entry,
        &to_entry,
    ))
}

/// Port of `planCuefieldTransitionFromCache` (`cuefield/mineradio-bridge.js:495`).
pub fn plan_cuefield_transition_from_cache(opts: Value) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "fromKey")?;
    mineradio_bridge::plan_cuefield_transition_from_cache(&opts)
}

/// Pure-Rust library function for `rust/app`: plans a transition with a beatmap cache lookup closure.
pub use mineradio_bridge::plan_cuefield_transition_with_cache;

/// Port of `buildMusicalProfile` (`cuefield/musical-profile.js:82`).
pub fn build_musical_profile(note_events: Value, options: Value) -> Result<Value, String> {
    let options = default_obj_check(&options, "minimumDuration")?;
    Ok(musical_profile::build_musical_profile(
        &note_events,
        &options,
    ))
}

/// Port of `compareMusicalProfiles` (`cuefield/musical-profile.js:130`).
pub fn compare_musical_profiles(first: Value, second: Value) -> Result<Value, String> {
    let first = default_obj_check(&first, "pitchClassProfile")?;
    let second = default_obj_check(&second, "pitchClassProfile")?;
    Ok(musical_profile::compare_musical_profiles(&first, &second))
}

/// Port of `compareLocalMusicalWindows` (`cuefield/musical-profile.js:165`).
pub fn compare_local_musical_windows(
    first: Value,
    second: Value,
    first_time: Value,
    second_time: Value,
) -> Result<Value, String> {
    Ok(musical_profile::compare_local_musical_windows(
        &first,
        &second,
        &first_time,
        &second_time,
    ))
}

/// Port of `distanceToWindow` (`cuefield/musical-profile.js:147`).
pub fn distance_to_window(time: Value, window: Value) -> Result<Value, String> {
    Ok(musical_profile::distance_to_window(&time, &window))
}

/// Port of `estimateKey` (`cuefield/musical-profile.js:37`).
pub fn estimate_key(profile: Value) -> Result<Value, String> {
    musical_profile::estimate_key(&profile)
}

/// Port of `keyCompatibility` (`cuefield/musical-profile.js:115`).
pub fn key_compatibility(first: Value, second: Value) -> Result<Value, String> {
    Ok(musical_profile::key_compatibility(&first, &second))
}

/// Port of `nearestReliableWindow` (`cuefield/musical-profile.js:157`).
pub fn nearest_reliable_window(profile: Value, time: Value) -> Result<Value, String> {
    Ok(musical_profile::nearest_reliable_window(&profile, &time))
}

/// Port of `fallbackListenFloor` (`cuefield/planner-contracts.js:29`).
pub fn fallback_listen_floor(duration_sec: Value) -> Result<Value, String> {
    Ok(planner_contracts::fallback_listen_floor(&duration_sec))
}

/// Port of `overlapContractFor` (`cuefield/planner-contracts.js:53`).
pub fn overlap_contract_for(recipe: Value) -> Result<Value, String> {
    Ok(planner_contracts::overlap_contract_for(&recipe))
}

/// Port of `resolveListeningFloor` (`cuefield/planner-contracts.js:38`).
pub fn resolve_listening_floor(structure_map: Value, duration_sec: Value) -> Result<Value, String> {
    Ok(planner_contracts::resolve_listening_floor(
        &structure_map,
        &duration_sec,
    ))
}

/// Port of `scoreOverlapContract` (`cuefield/planner-contracts.js:59`).
pub fn score_overlap_contract(overlap_sec: Value, contract: Value) -> Result<Value, String> {
    Ok(planner_contracts::score_overlap_contract(
        &overlap_sec,
        &contract,
    ))
}

/// Port of `buildSafetyTimelineForAnchors` (`cuefield/recipe-planner.js:903`).
pub fn build_safety_timeline_for_anchors(arg0: Value) -> Result<Value, String> {
    require_not_null(&arg0, "bLandingAt")?;
    Ok(recipe_planner::build_safety_timeline_for_anchors(&arg0))
}

/// Port of `measureTimelineWindow` (`cuefield/recipe-planner.js:64`).
pub fn measure_timeline_window(timeline: Value, threshold: Option<f64>) -> Result<Value, String> {
    Ok(recipe_planner::measure_timeline_window(
        &timeline, threshold,
    ))
}

/// Port of `planRecipeCandidates` (`cuefield/recipe-planner.js:1151`).
pub fn plan_recipe_candidates(
    from_profile: Value,
    to_profile: Value,
    opts: Value,
) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "sectionChoice")?;
    Ok(recipe_planner::plan_recipe_candidates(
        &from_profile,
        &to_profile,
        &opts,
    ))
}

/// Port of `analyzeSectionCandidates` (`cuefield/section-candidates.js:211`).
pub fn analyze_section_candidates(opts: Value) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "profile")?;
    Ok(section_candidates::analyze_section_candidates(&opts))
}

/// Port of `chooseTransitionCandidates` (`cuefield/section-candidates.js:296`).
pub fn choose_transition_candidates(
    from_analysis: Value,
    to_analysis: Value,
    opts: Value,
) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "exitBias")?;
    require_not_null(&from_analysis, "structureMap")?;
    require_not_null(&to_analysis, "structureMap")?;
    Ok(section_candidates::choose_transition_candidates(
        &from_analysis,
        &to_analysis,
        &opts,
    ))
}

/// Port of `scoreExit` (`cuefield/section-candidates.js:232`).
pub fn score_exit(candidate: Value) -> Result<Value, String> {
    Ok(section_candidates::score_exit(&candidate))
}

/// Port of `scoreEntry` (`cuefield/section-candidates.js:249`).
pub fn score_entry(candidate: Value) -> Result<Value, String> {
    Ok(section_candidates::score_entry(&candidate))
}

/// Port of `scoreCandidatePair` (`cuefield/section-candidates.js:268`).
pub fn score_candidate_pair(
    _exit: Value,
    _entry: Value,
    _from_analysis: Value,
    _to_analysis: Value,
    _exit_score: Value,
    _exits: Value,
) -> Result<Value, String> {
    Err("TypeError: exitScore is not a function".to_string())
}

/// Port of `buildShadowDiagnostics` (`cuefield/shadow-diagnostics.js:199`).
pub fn build_shadow_diagnostics(profile: Option<Value>) -> Result<Value, String> {
    Ok(shadow_diagnostics::build_shadow_diagnostics(&opt_val(
        profile,
    )))
}

/// Port of `buildStructureMap` (`cuefield/structure-map.js:185`).
pub fn build_structure_map(opts: Value) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "profile")?;
    Ok(structure_map::build_structure_map(&opts))
}

/// Port of `buildTransitionArtifact` (`cuefield/transition-artifact.js:169`).
pub fn build_transition_artifact(arg0: Value) -> Result<Value, String> {
    let arg0 = default_obj_check(&arg0, "from")?;
    Ok(transition_artifact::build_transition_artifact(&arg0))
}

/// Port of `computeTransitionArtifactId` (`cuefield/transition-artifact.js:145`).
pub fn compute_transition_artifact_id(artifact: Value) -> Result<Value, String> {
    Ok(transition_artifact::compute_transition_artifact_id(
        &artifact,
    ))
}

/// Port of `verifyTransitionArtifact` (`cuefield/transition-artifact.js:158`).
pub fn verify_transition_artifact(artifact: Value) -> Result<Value, String> {
    transition_artifact::verify_transition_artifact(&artifact)
}

/// Port of `evaluateTransitionPair` (`cuefield/transition-evaluator.js:214`).
pub fn evaluate_transition_pair(opts: Value) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "exit")?;
    Ok(transition_evaluator::evaluate_transition_pair(&opts))
}

/// Port of `inferStyleCompatibility` (`cuefield/transition-evaluator.js:166`).
pub fn infer_style_compatibility(
    from_analysis: Value,
    to_analysis: Value,
) -> Result<Value, String> {
    Ok(transition_evaluator::infer_style_compatibility(
        &from_analysis,
        &to_analysis,
    ))
}

/// Port of `isClosedOutgoingPhrase` (`cuefield/transition-evaluator.js:56`).
pub fn is_closed_outgoing_phrase(value: Value) -> Result<Value, String> {
    Ok(transition_evaluator::is_closed_outgoing_phrase(&value))
}

/// Port of `classifyTransitionRoute` (`cuefield/transition-router.js:85`).
pub fn classify_transition_route(opts: Value) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "fromProfile")?;
    Ok(transition_router::classify_transition_route(&opts))
}

/// Port of `chooseTransitionWindow` (`cuefield/transition-window-planner.js:1213`).
pub fn choose_transition_window(
    from_analysis: Value,
    to_analysis: Value,
    opts: Value,
) -> Result<Value, String> {
    let opts = default_obj_check(&opts, "recentRecipes")?;
    let from_analysis = default_obj_check(&from_analysis, "structureMap")?;
    let to_analysis = default_obj_check(&to_analysis, "structureMap")?;
    Ok(transition_window_planner::choose_transition_window(
        &from_analysis,
        &to_analysis,
        &opts,
    ))
}

/// Port of `isAnchoredLandingDiagnosticValid` (`cuefield/transition-window-planner.js:278`).
pub fn is_anchored_landing_diagnostic_valid(entry: Value, window: Value) -> Result<Value, String> {
    Ok(transition_window_planner::is_anchored_landing_diagnostic_valid(&entry, &window))
}

/// Port of `buildCuefieldVersion` (`cuefield/version.js:63`).
pub fn build_cuefield_version(arg0: Value) -> Result<Value, String> {
    version::build_cuefield_version(Some(&arg0))
}

/// Port of `cuefieldSourceFiles` (`cuefield/version.js:19`).
pub fn cuefield_source_files(root: Value) -> Result<Value, String> {
    version::cuefield_source_files(&root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn compressed_map(duration: f64) -> Value {
        let grid_step = 0.5;
        let mut camera_beats = Vec::new();
        let mut idx = 0_usize;
        let mut t = 0.0_f64;
        while t < duration {
            let downbeat = idx.is_multiple_of(16);
            camera_beats.push(json!([
                t,
                if downbeat { 0.78 } else { 0.42 },
                0.9,
                if downbeat { 0.7 } else { 0.35 },
                0.4,
                0.38,
                0.3,
                if downbeat { 1 } else { 0 },
                if downbeat { 7 } else { 0 },
                0.4,
                0.3,
                grid_step
            ]));
            idx += 1;
            t += grid_step;
        }
        json!({
            "duration": duration,
            "gridStep": grid_step,
            "cameraBeats": camera_beats,
            "edgeEvidence": {
                "audibleStart": 0.2,
                "audibleEnd": duration - 0.4,
                "containerEnd": duration,
                "confidence": 0.86
            }
        })
    }

    #[test]
    fn plans_cache_only_transition_with_handoff() {
        let a_entry = json!({ "key": "a", "meta": { "title": "A" }, "map": compressed_map(128.0) });
        let b_entry = json!({ "key": "b", "meta": { "title": "B" }, "map": compressed_map(112.0) });
        let opts = json!({
            "fromKey": "a",
            "toKey": "b",
            "fromLrc": "[00:16.00]one\n[00:32.00]two\n[01:04.00]one",
            "toLrc": "[00:08.00]three\n[00:24.00]four\n[00:56.00]three",
            "enableLiveEndCrossfadeFallback": true
        });
        let result = plan_cuefield_transition_with_cache(&opts, |key| match key {
            "a" => Some(a_entry.clone()),
            "b" => Some(b_entry.clone()),
            _ => None,
        })
        .expect("transition should succeed");
        assert_eq!(result.get("ok"), Some(&Value::Bool(true)));
        let tl = result
            .get("chosen")
            .and_then(|c| c.get("timeline"))
            .and_then(Value::as_array)
            .expect("timeline array");
        assert!(
            tl.iter()
                .any(|a| a.get("op").and_then(Value::as_str) == Some("handoff"))
        );
        let artifact = result.get("artifact").expect("artifact");
        assert_eq!(
            verify_transition_artifact(artifact.clone()),
            Ok(Value::Bool(true))
        );
    }

    #[test]
    fn rejects_bad_feedback_rating_and_tampered_artifact() {
        assert_eq!(
            build_cuefield_feedback_record(Some(json!({ "rating": 9 })), None),
            Err("RATING_MUST_BE_1_2_OR_3".to_string())
        );
        assert_eq!(
            verify_transition_artifact(json!({ "artifactId": "0".repeat(64) })),
            Err("TRANSITION_ARTIFACT_INTEGRITY_FAILED".to_string())
        );
    }

    #[test]
    fn round_uses_js_math_round_semantics() {
        assert_eq!(round(json!(-2.5), Some(0.0)).unwrap(), json!(-2));
        assert_eq!(round(json!(2.5), Some(0.0)).unwrap(), json!(3));
    }
}
