> [English](./LANGUAGE-V1-MIGRATION.en.md) · [中文](./LANGUAGE-V1-MIGRATION.md)

# Language v1 migration notes (batch 1–4)

> - version: `sico.language-v1-migration.v0`
> - date: 2026-11-29
> - scope: language v1 **batch 1–4** = [`RFC-0044`](../rfc/RFC-0044-language-v1-batch1.md), [`RFC-0046`](../rfc/RFC-0046-language-v1-batch2-for-loops-error-propagation-list-elements-v0.md), [`RFC-0048`](../rfc/RFC-0048-language-v1-batch3-infix-comparison-logical-and.md), [`RFC-0049`](../rfc/RFC-0049-language-v1-batch3-let-bound-if-match.md), [`RFC-0056`](../rfc/RFC-0056-language-v1-batch4-enum-payload-match-option.md)
> - requirement source: [`AGENT_GOAL.md §13`](../../AGENT_GOAL.md) "candidate syntax already has data-driven conclusions and migration history" + [`M25 plan §3.2`](../plans/M25-release-v1-completion.md) "migration notes for everything batch 1–3 changed"
> - evidence level: every behavioural conclusion on this page is quoted from the Compatibility section of an accepted RFC or from live in-repository artifacts; diagnostic codes were checked in [`diagnostics/catalog.json`](../../diagnostics/catalog.json)

This page is the **migration-history artifact of the v1.0 language freeze**. It answers one question: **moving source from pre-batch 1 to v1, which programs change behaviour, which start to fail, and which need their syntax changed.**

---

## 1. One-page conclusion

**The only changes that break in-service programs are two keyword introductions** (`for`/`in` and `some`/`none`). Every other change either relaxes a "previously typed refusal" to "accepted", or reclaims an internal surface that never entered a contract.

| Change | Breaking | Migration action |
|---|---|---|
| `for` / `in` become reserved words (RFC-0046) | **yes** | rename `for`/`in` used as identifiers |
| `some` / `none` become reserved words (RFC-0056) | **yes** | rename `some`/`none` used as identifiers |
| Comparison condition operand type message text renamed (RFC-0048) | affects only automation that matches on message text | match the channel code, not the text |
| `end if`/`end match` closing-mismatch probe message removed (RFC-0049) | affects only automation matching on that message | same as above |
| `<=` programs that were check-green / build-refused become accepted (RFC-0048) | behaviour added, not silent | no action; confirm the expected output |
| STEP-0628 Text decoding surface retired (RFC-0056) | breaking on the guest-visible surface, but it **never entered any accepted contract** | no action |
| Formatter’s one-space-on-each-side rule for the new operators (RFC-0048) | frozen corpus re-baseline | run `sico format` once |

**RFC-0044 (batch 1) breaks nothing**: its acceptance ruling verbatim is "additive lowering, previously-refused programs remain refused elsewhere, **no working program changes behavior**".

**Implementation-side verification of the breaking claim** (not just quoting the RFC; measured in the lexer): all four new reserved words are in place in [`crates/sico-lexer/src/lib.rs`](../../crates/sico-lexer/src/lib.rs) — `:383` `"none" => TokenKind::None`, `:391` `"some" => TokenKind::SomeKeyword`, `:395` `"for" => TokenKind::For`, `:396` `"in" => TokenKind::In`; the keyword table of [`sico-language-server`](../../crates/sico-language-server/src/lib.rs) lists `for`/`in`/`some`/`none` too. The message text rename is also in place at [`crates/sico-ir/src/lower/stmt.rs:842`](../../crates/sico-ir/src/lower/stmt.rs) and `:1382`.

---

## 2. Migration notes per RFC

### 2.1 RFC-0044 — language v1 batch 1 (infix `==`)

- **Nature**: purely additive lowering.
- **In-service programs**: zero behaviour change.
- **Migration action**: none.
- **Diagnostics**: no new code.

### 2.2 RFC-0046 — batch 2 (for loops, `?` error propagation, `List[I64|U64]`)

**Breaking point 1: `for` and `in` become reserved words.**

RFC-0046 §5 verbatim: a single-module program that never writes `for`/`in` **compiles byte-identically**; source that uses `for`/`in` as **identifiers** gets a typed diagnostic with span (**E1xxx family**).

```
Before: let for = 3;          # for used as an identifier
After:  # rename, e.g. let for_each = 3;
```

**Breaking point 2: `expr?` is only legal inside a function returning `Result[T, NumericError]`.** Otherwise **E3101**. `try expr` is still only a check-phase form.

**New syntax (all of it previously refused shapes)**:

| Shape | Lowering |
|---|---|
| `for x in expr` (`List[Text\|I64\|U64]`, `Map[Text,V]` keys, `Set[Text]` first-insertion order) | `while` + index + `list.get` on a generic CFG; **no new codegen mechanism** |
| `break` / `continue` | routed through the increment block |
| `let x = expr?` | the existing `match` shape (`ok` binds `x`, `error` returns the source `Result` as-is); **no new IR operation** |

**Frozen lowering snapshot = append-only** (RFC-0046 §5).

**Matrix rows**: `for-loops-iterables`, `error-propagation-question-mark`, `list-numeric-elements` are all green at `check/build/run` (enforced by [`validate-step-0131.ps1`](../../tools/validate-step-0131.ps1)).

### 2.3 RFC-0048 — batch 3 item 1 (infix `<` `<=` `>` `>=` `!=` `&&`)

**Breaking point 3: refusal message text renamed.**

Foreshadowed in RFC-0048 §7 and now in place — both [`crates/sico-ir/src/lower/stmt.rs:842`](../../crates/sico-ir/src/lower/stmt.rs) and `:1382` are:

```
"infix comparison condition operand types"
```

Replacing the old `unsupported: infix equality condition operand types`. **Same refusal channel, condition set narrowed** — automation that matched on the message **text** will no longer match; match on the channel/code instead.

**Behaviour added (not silent)**: `<=` is **already lexable today**, so today's "check green / build refused" programs, if their shape matches §3, **become accepted**, and if it does not match they become a **narrower and named** refusal (§7) — **never silently**.

**The other new forms were all lexical errors before** (`<`, `>`, `!`, `&`); relaxing them to accepted is purely additive.

**Formatter**: exactly **one space on each side** of every operator introduced by this RFC (`a < b`, `a != b`, `c1 && c2`); **no line break inside** the conditions those operators introduce; idempotent (formatting twice = once). The re-baseline slices of `crates/sico-format` and the guest `formatter.sico` must be **byte-identical** on the frozen corpus.

**New diagnostic**: **`E2025 INFIX_SWAP_OPERAND_NOT_ATOM`** — a non-atom operand in a `>`/`<=` (swap form) condition; the message names the rewrite shape (`b < a`), and the span points at the offending operand.

**No new identifier/keyword**; `in`/`not`/`and`/`or` remain **non-keywords**.

### 2.4 RFC-0049 — batch 3 item 2 (`let` binding `if`/`match`)

**Breaking point 4: the `end if`/`end match` closing-mismatch probe message disappears.**

RFC-0049 §4 verbatim: both forms are parse-refused today; relaxing them to accepted is purely additive; **no new token, no new keyword, no diagnostic code renumbering**; the `end if`/`end match` closing tokens are reused — the let head binds the block, and the **closing-mismatch probe message disappears, taken over by the real lowering**.

**New diagnostics** (append-only, no renumbering):

| Code | key | Trigger |
|---|---|---|
| `E2026` | `LET_BIND_ARM_NOT_EXPRESSION` | more than one expression in an arm; span = the offending statement |
| `E2027` | `LET_BIND_MISSING_ELSE` | `let x = if` missing `else:`; span = the let head |
| (reused) `E2001` | `TYPE_MISMATCH` | arm type mismatch, **no new code** |

**Composable with RFC-0048 independently**: `let x = if a < b:` holds, and the two do not depend on each other's acceptance.

**Formatter**: the head `let x = if cond:` (or `let x = match subject:`), arms indented one level, `else:`/`case …:` at the head's depth, the closing `end if`/`end match` at the head's depth; **each arm has exactly one expression, on its own line**.

### 2.5 RFC-0056 — batch 4 (enum payload match + `Option`)

**Breaking point 5: `some`/`none` become new keyword tokens.**

RFC-0056 Compatibility verbatim: all changes = relaxing existing typed refusals to accepted (additive), no in-service behaviour change; frozen serialisation bytes unchanged (D2 serde default); when `some`/`none` collide with a new identifier, **handle it under the existing keyword discipline** (following the `from` reserved-word precedent).

```
Before: let none = 1;            # none used as an identifier
After:  # rename, e.g. let none_items = 1;
```

**Breaking point 6: the STEP-0628 Text decoding surface is retired** — this is a **breaking change on a guest-visible surface**, but that surface **never entered any accepted contract** ([`RFC-0052`](../rfc/RFC-0052-native-ui-source-binding-v0.md) is still draft on dev), and ui@1's guest-visible capability has not claimed to meet any M24 gate, so the **reclaim window is cheapest before accepted**. For the v1.0 release surface: **no migration action**.

**New diagnostic**: **`E2028 HOST_ENUM_SHAPE_MISMATCH`**.

**Security surface**: no new authority, no new host capability; the event payload is in-process data; ui@1's default-deny authority surface and limit checks are unchanged.

---

## 3. Diagnostic code ledger (checked in the live catalog)

[diagnostics/catalog.json](../../diagnostics/catalog.json) measures `catalog_version: 0` and **51** codes in total. All five codes added by batch 1–4 are in place, and their keys are **verbatim identical** to the RFC foreword:

| Code | key | Source |
|---|---|---|
| `E2025` | `INFIX_SWAP_OPERAND_NOT_ATOM` | RFC-0048 |
| `E2026` | `LET_BIND_ARM_NOT_EXPRESSION` | RFC-0049 |
| `E2027` | `LET_BIND_MISSING_ELSE` | RFC-0049 |
| `E2028` | `HOST_ENUM_SHAPE_MISMATCH` | RFC-0056 |
| `E2029` | `UNRESOLVED_NAME` | sequential same-name `for` rebinding shadow-stack fix ([`STEP-0660`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0660-m22-e2029-rebind-and-versioned-corpus-baseline.md)) |

The measured `message_template` of `E2025`: `non-atom operand in a swap-form {operator} condition; evaluate the operand into a binding first or rewrite as {rewrite}`, `required_arguments = [operator, rewrite]`.

**Discipline preserved**: all append-only, **no renumbering**, the E8xxx reserved partition and the E1014–E1016 registration boundary unchanged.

---

## 4. Support-matrix row consistency check

Measured against [tests/language-matrix/application-profile-v0.json](../../tests/language-matrix/application-profile-v0.json): **executable 34 rows / refused 31 rows**.

### 4.1 All batch 1–4 rows are in place

| Batch | RFC | Matrix rows |
|---|---|---|
| batch 1 | RFC-0044 | `infix-equality-conditions` |
| batch 2 | RFC-0046 | `stdlib-batch-2-byte-text`, `stdlib-batch-2-collections`, `for-loops-iterables`, `error-propagation-question-mark` |
| batch 3 | RFC-0048 + RFC-0049 | `infix-comparison-conditions`, `let-bound-if-match` |
| batch 4 | RFC-0056 | `enum-payload-match-option-v0` |

The corresponding refusal rows: `infix-swap-form-non-atom-operands`, `disjunction-negation-operators`, `chained-comparisons-and-value-position-and`, `expression-position-conditions`, `let-bind-arm-shape-violations`, `user-enum-option-function-boundary`.

### 4.2 Two duplicate rows found (inconsistent; needs a ruling)

RFC-0046's same feature exists as **two rows**; the long-named row carries the full schema and the short-named row only has `notes`:

| Short-named row (no `step`/`rfc`/`semantics`) | Long-named row (with `step`/`rfc`/`semantics`/`notes`) |
|---|---|
| `for-loops` | `for-loops-iterables` |
| `error-propagation` | `error-propagation-question-mark` |

**Ownership investigated**: [`validate-step-0131.ps1`](../../tools/validate-step-0131.ps1) enforces only the long-named rows (`for-loops-iterables`, `error-propagation-question-mark`, `list-numeric-elements`), and **the short-named rows `for-loops` / `error-propagation` have no reference at all** ⇒ they are residual duplicate rows.

**This artifact does not delete them on its own**: deleting would change a versioned matrix contract, which is an owner ruling item. **Suggestion**: in the next slice, under the append-only discipline, **do not delete rows**, only add a `superseded_by` field on the short-named rows pointing at the long-named rows, and make the validator refuse mutually exclusive claims about the two rows. Decide on real deletion only after owner confirmation.

---

## 5. How to check that your codebase migrates cleanly

1. **Search for reserved-word collisions** (two places):

   ```bash
   grep -rnE '\b(for|in)\b' --include='*.sico' .
   grep -rnE '\b(some|none)\b' --include='*.sico' .
   ```

   Only hits **used as identifiers** matter (`let for = …`, `fn in(…)`), not uses of the new syntax.
2. **Search for automation that matches on message text**: `infix equality condition operand types`, and the `end if`/`end match` closing-mismatch message — switch to matching on code/channel.
3. **Re-run the formatter**: `sico format` (idempotent, formatting twice = once).
4. **Run the frozen corpus**: the batch 1–4 exit corpus is registered in the matrix `exit-corpus` section; `for-loop-words.sico`, `for-loop-collections.sico`, `error-propagation.sico` and the rest are **byte-exact** through the real runner.

---

## 6. Not covered by this page (registered honestly)

- **RFC-0047 (records) is not among the five RFCs of batch 1–4**, but the matrix row `records-v0-user-records` exists; its migration notes stand separately.
- The measured status marks of [`SEMANTICS.md`](../../SEMANTICS.md) are **28 【确认】 / 45 【草案】**, and the **freeze-status upgrade is not yet done**; the gap has been quantified to a rule-able granularity, see [`semantics-draft-bucketing-v0`](../reports/semantics-draft-bucketing-v0.md): **24 draft rules already have positive/negative examples in the authoritative oracle corpus and their topics are inside executable matrix rows** (the status marks are stale, so promoting them to 【确认】 needs no new design ruling), and **21 have zero positive/negative examples** (of which 16 topics are still on the executable surface and need a corpus built first). **This item is on the language-contract surface and stays with the owner.**
- [`RFC-0003`](../rfc/RFC-0003-numeric-representation-v0.md) is still `proposed` (the numeric representation surface is not final); the measured matrix `refused` section **already has** the `unbounded-int-at-abi` row (message `unbounded Int parameter`) ⇒ the unbounded `Int` gap **is registered in the executable matrix**, and what v1.0 freezes is the fixed-width `I64/U64` subset. Closure options A/B/C await the owner's ruling (see [`STEP-0668 §10`](https://github.com/ImmortalWing/sico/blob/archive-v0.0.2-history/docs/steps/STEP-0668-m25-section13-inventory-and-bundle-manifest.md)).
- Disposal of the duplicate short-named matrix rows awaits the owner's ruling (see §4.2).
