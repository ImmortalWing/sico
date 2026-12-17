> [English](./README.en.md) · [中文](./README.md)

# Sico audit documentation

This directory records Sico's execution process, phase state, decisions and verification evidence from design through release. The direction, semantic, syntax and development documents at the repository root remain the formal design entry point; this directory answers, for each step, why, what was done, how it was verified, and what comes next.

## Current state

- [User manual](../README.en.md)
- [Core mainline logic and pitfalls summary](./ARCHITECTURE-AND-PITFALLS.md)
- [Detailed user manual index](./user-guide/README.en.md)
- [Sico development manual](./development/README.md)
- [Current M22 handoff manuscript](./handoff-m22.md)
- [M22–M26 single-step execution cards](./plans/M22-M26-execution-cards.md)
- [Current status](./STATUS.md)
- [Phase roadmap](./ROADMAP.md)
- [Phase execution plans](./plans/README.md)
- [M8 Script Profile plan](./plans/M8-script-profile.md)
- [M9 streaming/async/interactive plan](./plans/M9-streaming-async-interactive.md)
- [M10 Runtime observability/debugging plan](./plans/M10-runtime-observability-debugging.md)
- [M10 observability/debug machine contract](../observability/README.md)
- [M11 bounded structured-concurrency Runtime plan](./plans/M11-structured-concurrency-runtime.md)
- [M12 Secure HTTP Provider/Automation SDK plan](./plans/M12-secure-http-automation-sdk.md)
- [M14 application-ready language baseline plan](./plans/M14-application-ready-language.md)
- [M15 Web/UI platform plan](./plans/M15-web-ui-platform.md)
- [M16 Native Automation Host plan](./plans/M16-native-automation-host.md)
- [M17 vision and model-package ecosystem plan](./plans/M17-vision-ml-ecosystem.md)
- [M18 representative AI applications and external pilots plan](./plans/M18-ai-application-pilots.md)
- [M19 production engineering and release readiness plan](./plans/M19-production-engineering.md)
- [M20 cross-platform Runtime, language v1 and completion audit plan](./plans/M20-platform-breadth-language-v1.md)
- [M21 developer experience, second stdlib batch and ecosystem activation plan](./plans/M21-developer-experience-and-stdlib.md)
- [M22 compiler self-bootstrap track plan](./plans/M22-compiler-self-host.md)
- [M23 language v1 batch 3 (expression ergonomics) plan](./plans/M23-language-v1-batch-3.md)
- [M24 vision closure and GUI application pilot plan](./plans/M24-vision-closure-gui-application-pilot.md)
- [M25 v1.0 release — platform breadth, completion audit and product exit plan](./plans/M25-release-v1-completion.md)
- [M26 PDF document processing plan](./plans/M26-pdf-document-processing.md)
- [M27 Harness-AI script and orchestration plan](./plans/M27-harness-ai-script-orchestration.md)
- [M28 native UI interaction, motion and control extension plan](./plans/M28-native-ui-interaction-motion-controls.md)
- [M22–M26 route replan v1](./plans/M22-M26-route-replan-v1.md)
- [M22 restart assessment v1](./plans/M22-restart-assessment-v1.md)
- [M14–M26 milestone route review (2026-09-24)](./reports/m14-m26-milestone-audit-2026-09-24.md)
- [M9 exit audit](./reports/m9-exit-audit-v0.md)
- [M7 and project exit audit](./reports/m7-exit-audit.md)
- [Android, HarmonyOS and Linux platform development manual](./platforms/README.md)

## Decision and evidence records

- [Architecture decision ADR](./adr/README.md)
- [Language and interface RFC](./rfc/README.md)
- [Experiments and verification reports](./reports/README.md)
- [M22 fuel sensitivity and other verification evidence](./evidence/m22/README.md)

## Historical archive

- Historical step records (`docs/steps/`), the running ledger (`docs/ledger/`), the old handoff slips (`docs/handoffs/`) and the early prototypes are fully archived on the Git branch `archive-v0.0.2-history`; the current trunk keeps only the live design and decision documents.

## Templates

- [Step template](./templates/STEP.md)
- [ADR template](./templates/ADR.md)
- [RFC template](./templates/RFC.md)
- [Report template](./templates/REPORT.md)

## Rules

- Non-trivial work uses a non-reusable `STEP-xxxx` number;
- Critical engineering decisions use an ADR, language/WIT/diagnostic decisions use an RFC;
- Experimental data must go into a report together with a reproducible method;
- Documented state must agree with the repository's real state;
- Cancelled or superseded records keep their history and are not deleted outright.
