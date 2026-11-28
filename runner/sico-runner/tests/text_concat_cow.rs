//! Regression for the amortized persistent `text.concat` / `bytes.concat`
//! helper: linear builders reuse spare capacity in place (amortized O(n)),
//! while appending from an older alias forks without mutating newer values,
//! self-concatenation stays intact, and 2,000 loop appends finish well within
//! a tight fuel budget.

use sico_runner::{
    CancelToken, FsGrants, NetGrants, RunOutcome, Runner, RunnerLimits, ScriptInput,
};

const SOURCE: &str = r#"record ScriptInput:
  field arguments: List[Text]
  field stdin: Bytes
end record

record ScriptOutput:
  field stdout: Bytes
  field stderr: Bytes
  field exit_code: I64
end record

enum ScriptErrorCode:
  case InvalidInput
  case ResourceLimit
  case DomainError
  case Cancelled
end enum

record ScriptError:
  field code: ScriptErrorCode
  field message: Text
end record

function main(input: ScriptInput) returns Result[ScriptOutput, ScriptError]:
  let t1 = sico.text.concat("ab", "cd")
  let t2 = sico.text.concat(t1, "ef")
  let t_branch = sico.text.concat(t1, "XY")
  let t_self = sico.text.concat(t2, t2)
  let t_empty_l = sico.text.concat("", t2)
  let t_empty_r = sico.text.concat(t2, "")
  let t_empty_branch = sico.text.concat(t_empty_l, "!")

  let acc = ""
  let i = U64.literal(0)
  while U64.less_than(i, U64.literal(2000)):
    set acc = sico.text.concat(acc, "abcd")
    match U64.checked_add(i, U64.literal(1)):
      case ok(next):
        set i = next
      case error(_):
        break
    end match
  end while

  let s1 = sico.text.concat(t1, sico.text.concat("|", t2))
  let s2 = sico.text.concat(t_branch, sico.text.concat("|", t_self))
  let s3 = sico.text.concat(t_empty_r, sico.text.concat("|", t_empty_branch))
  let len_text = sico.u64.to_text(sico.text.length(acc))
  let summary = sico.text.concat(s1, sico.text.concat("|", sico.text.concat(s2, sico.text.concat("|", sico.text.concat(s3, sico.text.concat("|", len_text))))))
  return ok(ScriptOutput(stdout: sico.text.encode(summary), stderr: sico.text.encode(""), exit_code: I64.literal(0)))
end function
"#;

#[test]
fn concat_reuses_linear_capacity_forks_stale_aliases_and_scales_linearly() {
    let directory =
        std::env::temp_dir().join(format!("sico-text-concat-cow-{}", std::process::id()));
    if directory.exists() {
        std::fs::remove_dir_all(&directory).unwrap();
    }
    std::fs::create_dir(&directory).unwrap();
    let source = directory.join("text_concat_cow.sico");
    let component = directory.join("text_concat_cow.component.wasm");
    std::fs::write(&source, SOURCE).unwrap();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let exit = sico_cli::run(
        [
            std::ffi::OsString::from("sico"),
            std::ffi::OsString::from("build"),
            std::ffi::OsString::from("--profile"),
            std::ffi::OsString::from("script-v0"),
            std::ffi::OsString::from("--output"),
            component.as_os_str().to_owned(),
            source.as_os_str().to_owned(),
        ],
        &mut std::io::empty(),
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(exit, 0, "{}", String::from_utf8_lossy(&stderr));

    let bytes = std::fs::read(&component).unwrap();
    let runner = Runner::new().unwrap();
    let prepared = runner
        .prepare_program_with_net(&bytes, &FsGrants::default(), &NetGrants::default())
        .unwrap();
    let outcome = prepared
        .run(
            &ScriptInput {
                arguments: Vec::new(),
                stdin: Vec::new(),
            },
            &RunnerLimits::default(),
            &CancelToken::new(),
        )
        .unwrap();
    let RunOutcome::Output(output) = outcome else {
        panic!("expected script output, got {outcome:?}");
    };
    assert_eq!(output.exit_code, 0);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "abcd|abcdef|abcdXY|abcdefabcdef|abcdef|abcdef!|8000"
    );
    let _ = std::fs::remove_dir_all(&directory);
}
