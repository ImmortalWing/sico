//! M22 regression: the self-host link unit must lower inside the frozen IR
//! verifier limits.  STEP-0249 repaired the `control_while_function_ir`
//! 256-local overflow by extracting `while_bytes_at_rhs_packed`; this test
//! pins every function of the assembled parser link unit to the verifier
//! bounds so the frontier cannot silently regress into a fail-closed build.

use sico_ir::{ModuleImport, lower_core_modules};
use sico_source::{SourceFile, SourceId};

const DRIVER_SOURCE: &str = include_str!("../../../selfhost/parser_driver.sico");
const PARSER_SOURCE: &str = include_str!("../../../selfhost/parser.sico");

#[test]
fn selfhost_link_unit_stays_inside_ir_verifier_limits() {
    let entry = SourceFile::from_text(SourceId::new(0), "parser_driver.sico", DRIVER_SOURCE)
        .expect("driver source is bounded");
    let parser = SourceFile::from_text(SourceId::new(1), "parser.sico", PARSER_SOURCE)
        .expect("parser source is bounded");
    let imports = vec![ModuleImport {
        name: "parser",
        source: &parser,
    }];
    let module = lower_core_modules(&entry, &imports, &[]).expect("link unit lowers");

    assert!(
        module.functions.len() <= sico_ir::MAX_FUNCTIONS,
        "function count {} exceeds {}",
        module.functions.len(),
        sico_ir::MAX_FUNCTIONS
    );
    for (index, function) in module.functions.iter().enumerate() {
        let instructions: usize = function.blocks.iter().map(|b| b.instructions.len()).sum();
        assert!(
            function.locals.len() <= sico_ir::MAX_LOCALS_PER_FUNCTION,
            "function[{index}] carries {} locals, limit {}",
            function.locals.len(),
            sico_ir::MAX_LOCALS_PER_FUNCTION
        );
        assert!(
            function.blocks.len() <= sico_ir::MAX_BLOCKS_PER_FUNCTION,
            "function[{index}] carries {} blocks",
            function.blocks.len()
        );
        assert!(
            instructions <= sico_ir::MAX_INSTRUCTIONS_PER_FUNCTION,
            "function[{index}] carries {instructions} instructions"
        );
    }
    // The repair target itself: report the tightest function so the next
    // frontier extension knows how much headroom remains.
    let busiest = module
        .functions
        .iter()
        .map(|function| function.locals.len())
        .max()
        .unwrap_or(0);
    let busiest_name = module
        .functions
        .iter()
        .max_by_key(|function| function.locals.len())
        .map(|function| function.name.as_str())
        .unwrap_or("");
    println!(
        "busiest function: {busiest_name} at {busiest} locals (limit {}), headroom {}",
        sico_ir::MAX_LOCALS_PER_FUNCTION,
        sico_ir::MAX_LOCALS_PER_FUNCTION - busiest
    );
    let mut ranked: Vec<(usize, &str)> = module
        .functions
        .iter()
        .map(|function| (function.locals.len(), function.name.as_str()))
        .collect();
    ranked.sort_by_key(|&(locals, _)| std::cmp::Reverse(locals));
    for (locals, name) in ranked.iter().take(5) {
        println!("  {name}: {locals} locals");
    }
    // STEP-0341: the match stack cost general_while_function_ir four locals
    // (240 -> 244). The headroom floor moves from 16 to 12 so the guard still
    // trips on any further growth while the nested-match frontier slices
    // (both-arms-return, header-region matches) land; the hard
    // MAX_LOCALS_PER_FUNCTION ceiling above is unchanged.
    // STEP-0342: the deferred-join scan variable is split out of the reused
    // gmt_len slot (gdefer_scan, 244 -> 245) so the match-stack length is not
    // clobbered by deferred-block assembly; the floor moves 12 -> 11.
    // STEP-0343: the while-frame stack and the match stack are physically
    // truncated on pop (gwf_keep accumulator + gmt_depth_next case binding +
    // one match-subject temporary, 245 -> 248) so sibling whiles/matches
    // cannot re-read stale frame slots; the floor moves 11 -> 8. gw widenings
    // beyond this must extract helpers (the STEP-0249 pattern) rather than
    // grow the walk function further.
    // STEP-0711: scalar_ir (252 -> 245) and general_while_function_ir
    // (252 -> 245) both overflowed the <=248 frontier and were brought back
    // under the STEP-0249 extract-helper pattern. The general-CFG lowering
    // makes every non-`#` `let` a mutable local cell (crates/sico-ir/src/
    // lower/stmt.rs), so extracting a helper only removes a cell when the
    // call is inlined at its consumption point — an intermediate
    // `let X = helper(...)` merely re-creates the cell. `scalar_general_route_count`
    // therefore relocates the route scan and is called inline at its two
    // use sites, and the single-use pure `gw_find_code_text` / `next_index`
    // bindings are inlined at their single use sites. The guard floor stays
    // at 8; busiest is now 248 (control_while_function_ir, already 248 at
    // baseline), with scalar_ir and general_while_function_ir at 245.
    assert!(
        busiest + 8 <= sico_ir::MAX_LOCALS_PER_FUNCTION,
        "busiest function holds {busiest} locals; frontier work needs headroom"
    );
}
