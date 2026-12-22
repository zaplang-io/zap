---
title: Locate missing struct methods and typed exception attributes
status: accepted
date: 2026-12-22
issue: 2536
---

A call to a missing method on a statically known struct and a read of an
unknown attribute on a typed built-in exception produce ZAP4065 during semantic
analysis. The diagnostic underlines the member name. This makes the error
available to the language server, `zap ir`, and `zap build` before IR lowering.
A caught OS or TLS exception retains its class for this check and
keeps its optional OS or TLS metadata.

Calling a function-typed field as `value.field(...)` is not supported yet (#2556); the diagnostic names the field and suggests binding it first.
