//! Static semantic analysis over deterministic Sico HIR.

#![forbid(unsafe_code)]

mod checker;
mod diagnostics;
mod resolver;
mod types;

pub use diagnostics::{
    Analysis, AnalyzeError, DiagnosticArgument, FactId, MAX_SEMANTIC_DIAGNOSTICS,
    SemanticDiagnostic, SemanticFact, SemanticFactKind,
};
pub use resolver::{
    analyze, analyze_with_interfaces, analyze_with_modules, declared_interfaces, exported_functions,
};
pub use types::{ImportedFunction, ModelInterface, PackageInterface, Type};

#[allow(unused_imports)]
use sico_source::SourceFile;
#[allow(unused_imports)]
use std::collections::BTreeMap;

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use serde_json::Value as JsonValue;
    use sico_source::SourceId;

    use super::*;

    #[test]
    fn numbers_and_nominal_cases_match_the_registered_oracle() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let map: JsonValue = serde_json::from_str(
            &fs::read_to_string(repository.join("diagnostics/semantic-case-map.json")).unwrap(),
        )
        .unwrap();
        let expected: BTreeMap<_, _> = map["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| {
                case["case"].as_str().unwrap().starts_with("NUM-")
                    || case["case"].as_str().unwrap().starts_with("NOM-")
            })
            .map(|case| (case["case"].as_str().unwrap().to_owned(), case.clone()))
            .collect();
        assert_eq!(expected.len(), 9);

        let mut paths = Vec::new();
        collect_sico(
            &repository.join("syntax-candidates/b/numbers-units"),
            &mut paths,
        );
        collect_sico(
            &repository.join("syntax-candidates/b/nominal-invariants"),
            &mut paths,
        );
        paths.sort();
        assert_eq!(paths.len(), 16);
        let mut accepted = 0;
        let mut rejected = 0;
        for (index, path) in paths.iter().enumerate() {
            let source = SourceFile::from_bytes(
                SourceId::new(u32::try_from(index).unwrap()),
                path.display().to_string(),
                &fs::read(path).unwrap(),
            )
            .unwrap();
            let analysis = analyze(&source).unwrap();
            assert_eq!(analysis, analyze(&source).unwrap());
            assert!(!analysis.facts.is_empty(), "{}", path.display());
            assert!(
                analysis
                    .facts
                    .windows(2)
                    .all(|pair| pair[0].id < pair[1].id),
                "{}: {:?}",
                path.display(),
                analysis.facts
            );
            assert!(
                analysis
                    .facts
                    .iter()
                    .all(|fact| source.span(fact.range).is_some())
            );
            assert!(
                analysis
                    .facts
                    .windows(2)
                    .all(|pair| pair[0].id < pair[1].id)
            );
            if source.text().contains("// expect: accept") {
                accepted += 1;
                assert!(
                    analysis.diagnostics.is_empty(),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            } else {
                rejected += 1;
                let case_id = metadata(source.text(), "case");
                let oracle = &expected[case_id];
                assert_eq!(
                    analysis.diagnostics.len(),
                    1,
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
                let diagnostic = &analysis.diagnostics[0];
                assert_diagnostic_matches(diagnostic, oracle);
                assert!(source.span(diagnostic.range).is_some());
            }
        }
        assert_eq!((accepted, rejected), (7, 9));
    }

    #[test]
    fn match_and_result_cases_match_the_registered_oracle() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let map: JsonValue = serde_json::from_str(
            &fs::read_to_string(repository.join("diagnostics/semantic-case-map.json")).unwrap(),
        )
        .unwrap();
        let expected: BTreeMap<_, _> = map["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| {
                let id = case["case"].as_str().unwrap();
                id.starts_with("MATCH-") || id.starts_with("RESULT-")
            })
            .map(|case| (case["case"].as_str().unwrap().to_owned(), case.clone()))
            .collect();
        assert_eq!(expected.len(), 8);

        let mut paths = Vec::new();
        collect_sico(
            &repository.join("syntax-candidates/b/exhaustive-match"),
            &mut paths,
        );
        collect_sico(
            &repository.join("syntax-candidates/b/result-mapping"),
            &mut paths,
        );
        paths.sort();
        assert_eq!(paths.len(), 14);
        let mut accepted = 0;
        let mut rejected = 0;
        for (index, path) in paths.iter().enumerate() {
            let source = SourceFile::from_bytes(
                SourceId::new(u32::try_from(index).unwrap()),
                path.display().to_string(),
                &fs::read(path).unwrap(),
            )
            .unwrap();
            let analysis = analyze(&source).unwrap();
            assert_eq!(analysis, analyze(&source).unwrap());
            if source.text().contains("// expect: accept") {
                accepted += 1;
                assert!(
                    analysis.diagnostics.is_empty(),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            } else {
                rejected += 1;
                let oracle = &expected[metadata(source.text(), "case")];
                assert_eq!(
                    analysis.diagnostics.len(),
                    1,
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
                assert_diagnostic_matches(&analysis.diagnostics[0], oracle);
                assert!(source.span(analysis.diagnostics[0].range).is_some());
            }
            assert!(
                analysis
                    .facts
                    .iter()
                    .all(|fact| source.span(fact.range).is_some())
            );
        }
        assert_eq!((accepted, rejected), (6, 8));
    }

    #[test]
    fn capability_and_component_cases_match_the_registered_oracle() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let map: JsonValue = serde_json::from_str(
            &fs::read_to_string(repository.join("diagnostics/semantic-case-map.json")).unwrap(),
        )
        .unwrap();
        let expected: BTreeMap<_, _> = map["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| {
                let id = case["case"].as_str().unwrap();
                id.starts_with("CAP-") || id.starts_with("COMP-")
            })
            .map(|case| (case["case"].as_str().unwrap().to_owned(), case.clone()))
            .collect();
        assert_eq!(expected.len(), 4);

        let mut paths = Vec::new();
        collect_sico(
            &repository.join("syntax-candidates/b/effects-capabilities"),
            &mut paths,
        );
        collect_sico(
            &repository.join("syntax-candidates/b/component-call"),
            &mut paths,
        );
        paths.sort();
        assert_eq!(paths.len(), 8);
        let mut accepted = 0;
        let mut rejected = 0;
        for (index, path) in paths.iter().enumerate() {
            let source = SourceFile::from_bytes(
                SourceId::new(u32::try_from(index).unwrap()),
                path.display().to_string(),
                &fs::read(path).unwrap(),
            )
            .unwrap();
            let analysis = analyze(&source).unwrap();
            assert_eq!(analysis, analyze(&source).unwrap());
            if source.text().contains("// expect: accept") {
                accepted += 1;
                assert!(
                    analysis.diagnostics.is_empty(),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            } else {
                rejected += 1;
                let oracle = &expected[metadata(source.text(), "case")];
                assert_eq!(
                    analysis.diagnostics.len(),
                    1,
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
                assert_diagnostic_matches(&analysis.diagnostics[0], oracle);
                assert!(source.span(analysis.diagnostics[0].range).is_some());
            }
            assert!(
                analysis
                    .facts
                    .windows(2)
                    .all(|pair| pair[0].id < pair[1].id),
                "{}: {:?}",
                path.display(),
                analysis.facts
            );
            assert!(
                analysis
                    .facts
                    .iter()
                    .all(|fact| source.span(fact.range).is_some())
            );
        }
        assert_eq!((accepted, rejected), (4, 4));
    }

    #[test]
    fn resource_task_and_stream_cases_match_the_registered_oracle() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let map: JsonValue = serde_json::from_str(
            &fs::read_to_string(repository.join("diagnostics/semantic-case-map.json")).unwrap(),
        )
        .unwrap();
        let expected: BTreeMap<_, _> = map["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| {
                let id = case["case"].as_str().unwrap();
                id.starts_with("RES-") || id.starts_with("TASK-") || id.starts_with("STREAM-")
            })
            .map(|case| (case["case"].as_str().unwrap().to_owned(), case.clone()))
            .collect();
        assert_eq!(expected.len(), 10);

        let mut paths = Vec::new();
        for group in ["affine-resources", "future-task", "stream"] {
            collect_sico(
                &repository.join("syntax-candidates/b").join(group),
                &mut paths,
            );
        }
        paths.sort();
        assert_eq!(paths.len(), 16);
        let mut accepted = 0;
        let mut rejected = 0;
        for (index, path) in paths.iter().enumerate() {
            let source = SourceFile::from_bytes(
                SourceId::new(u32::try_from(index).unwrap()),
                path.display().to_string(),
                &fs::read(path).unwrap(),
            )
            .unwrap();
            let analysis = analyze(&source).unwrap();
            assert_eq!(analysis, analyze(&source).unwrap());
            if source.text().contains("// expect: accept") {
                accepted += 1;
                assert!(
                    analysis.diagnostics.is_empty(),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            } else {
                rejected += 1;
                let oracle = &expected[metadata(source.text(), "case")];
                assert_eq!(
                    analysis.diagnostics.len(),
                    1,
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
                assert_diagnostic_matches(&analysis.diagnostics[0], oracle);
                assert!(source.span(analysis.diagnostics[0].range).is_some());
            }
            assert!(
                analysis
                    .facts
                    .windows(2)
                    .all(|pair| pair[0].id < pair[1].id)
            );
            assert!(
                analysis
                    .facts
                    .iter()
                    .all(|fact| source.span(fact.range).is_some())
            );
        }
        assert_eq!((accepted, rejected), (6, 10));
    }

    #[test]
    fn revision_cases_match_the_registered_oracle() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let map: JsonValue = serde_json::from_str(
            &fs::read_to_string(repository.join("diagnostics/semantic-case-map.json")).unwrap(),
        )
        .unwrap();
        let expected: BTreeMap<_, _> = map["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| case["case"].as_str().unwrap().starts_with("REV-"))
            .map(|case| (case["case"].as_str().unwrap().to_owned(), case.clone()))
            .collect();
        // 4 = registered `REV-` cases in the oracle map (REV-101, REV-102,
        // REV-201, REV-203). REV-201/REV-203 were registered by STEP-0584;
        // before that the map carried only the two `REV-1xx` entries.
        assert_eq!(expected.len(), 4);

        let mut paths = Vec::new();
        collect_sico(&repository.join("syntax-candidates/b/revision"), &mut paths);
        paths.sort();
        // 7 = syntax-candidates/b/revision recursive `.sico` census post-merge
        // 7bcdc35 (4 -> 7; +3 revision valid/invalid cases frozen with the
        // 235-entry corpus refreeze, STEP-0279..0283).
        assert_eq!(paths.len(), 7);
        let mut accepted = 0;
        let mut rejected = 0;
        for (index, path) in paths.iter().enumerate() {
            let source = SourceFile::from_bytes(
                SourceId::new(u32::try_from(index).unwrap()),
                path.display().to_string(),
                &fs::read(path).unwrap(),
            )
            .unwrap();
            let analysis = analyze(&source).unwrap();
            assert_eq!(analysis, analyze(&source).unwrap());
            if source.text().contains("// expect: accept") {
                accepted += 1;
                assert!(
                    analysis.diagnostics.is_empty(),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            } else {
                rejected += 1;
                let oracle = &expected[metadata(source.text(), "case")];
                assert_eq!(
                    analysis.diagnostics.len(),
                    1,
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
                assert_diagnostic_matches(&analysis.diagnostics[0], oracle);
                assert!(source.span(analysis.diagnostics[0].range).is_some());
            }
            assert!(
                analysis
                    .facts
                    .windows(2)
                    .all(|pair| pair[0].id < pair[1].id)
            );
            assert!(
                analysis
                    .facts
                    .iter()
                    .all(|fact| source.span(fact.range).is_some())
            );
        }
        // 3 accept / 4 reject = `// expect: accept` marker split of the 7
        // revision cases (2/2 -> 3/4).
        assert_eq!((accepted, rejected), (3, 4));
    }

    #[test]
    fn remaining_b_groups_do_not_receive_unowned_diagnostics() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../syntax-candidates/b");
        let mut paths = Vec::new();
        collect_sico(&root, &mut paths);
        paths.sort();
        // 66 = syntax-candidates/b recursive `.sico` census post-merge 7bcdc35
        // (58 -> 66; +8 cases added by the M22/M23/M24 lines and frozen with the
        // 235-entry corpus refreeze, STEP-0279..0283).
        assert_eq!(paths.len(), 66);
        for (index, path) in paths.iter().enumerate() {
            let path_text = path.to_string_lossy();
            let source = SourceFile::from_bytes(
                SourceId::new(u32::try_from(index).unwrap()),
                path.display().to_string(),
                &fs::read(path).unwrap(),
            )
            .unwrap();
            if path_text.contains("zero-indent-recovery-declaration") {
                // IND-003 is a parse-level reject (MISSING_FUNCTION_CLOSE, E1001): it has no AST/HIR.
                assert!(analyze(&source).is_err());
                continue;
            }
            let analysis = analyze(&source).unwrap();
            if path_text.contains("indentation") && path_text.contains("invalid") {
                // IND-004/IND-005 are owned by the semantic oracle (E4001/E7002).
                continue;
            }
            if !path_text.contains("numbers-units") && !path_text.contains("nominal-invariants") {
                assert!(
                    analysis
                        .diagnostics
                        .iter()
                        .all(|diagnostic| !diagnostic.code.starts_with("E2")),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            }
            if !path_text.contains("exhaustive-match") && !path_text.contains("result-mapping") {
                assert!(
                    analysis
                        .diagnostics
                        .iter()
                        .all(|diagnostic| !diagnostic.code.starts_with("E3")),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            }
            if !path_text.contains("effects-capabilities") && !path_text.contains("component-call")
            {
                assert!(
                    analysis.diagnostics.iter().all(|diagnostic| {
                        !diagnostic.code.starts_with("E4") && !diagnostic.code.starts_with("E6")
                    }),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            }
            if !path_text.contains("affine-resources")
                && !path_text.contains("future-task")
                && !path_text.contains("stream")
            {
                assert!(
                    analysis
                        .diagnostics
                        .iter()
                        .all(|diagnostic| !diagnostic.code.starts_with("E5")),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            }
            if !path_text.contains("revision") {
                assert!(
                    analysis
                        .diagnostics
                        .iter()
                        .all(|diagnostic| !diagnostic.code.starts_with("E7")),
                    "{}: {:?}",
                    path.display(),
                    analysis.diagnostics
                );
            }
        }
    }

    fn metadata<'a>(text: &'a str, key: &str) -> &'a str {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("// {key}: ")))
            .unwrap()
    }

    fn assert_diagnostic_matches(diagnostic: &SemanticDiagnostic, oracle: &JsonValue) {
        assert_eq!(diagnostic.code, oracle["code"]);
        assert_eq!(diagnostic.key, oracle["key"]);
        assert_eq!(diagnostic.message, oracle["expected_message"]);
        let expected_arguments: BTreeMap<_, _> = oracle["arguments"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, value)| {
                let value = if let Some(text) = value.as_str() {
                    DiagnosticArgument::Text(text.to_owned())
                } else {
                    DiagnosticArgument::List(
                        value
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|item| item.as_str().unwrap().to_owned())
                            .collect(),
                    )
                };
                (name.clone(), value)
            })
            .collect();
        assert_eq!(diagnostic.arguments, expected_arguments);
    }

    fn collect_sico(root: &Path, output: &mut Vec<std::path::PathBuf>) {
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_sico(&path, output);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "sico")
            {
                output.push(path);
            }
        }
    }
}
