//! Partial port of V8 src/parsing/rewriter.cc: script results emitted directly
//! into bytecode, without eliminating stores or enabling eval and labels.
//!
//! An empty statement completion inherits the preceding value. Declarations,
//! empty statements and blocks therefore leave the script register alone.
//! Statements with an undefined default reset it before executing their body.
//! Function frames have no such register and use the usual return path.

use super::Compiler;
use crate::Instruction::{Clear, Restore, Save};
use js_parser::Id;
use js_runtime::JsResult;

impl Compiler<'_> {
    pub(super) fn reset_result(&mut self) {
        if let Some(result) = self.result { self.emit(Clear(result)); }
    }

    pub(super) fn expression_statement(&mut self, expression: Id) -> JsResult<()> {
        self.visit(expression)?;
        if let Some(result) = self.result { self.emit(Save(result)); }
        Ok(())
    }

    pub(super) fn finally_body(&mut self, body: Id) -> JsResult<()> {
        let Some(result) = self.result else { return self.visit(body); };
        // InvokeFinally already saved the accumulator for return or throw.
        // Keep the pending result rooted separately. A break or continue from
        // cleanup bypasses the restore and carries the cleanup's own result.
        let saved = self.reserve(1)?;
        self.emit(Restore(result));
        self.emit(Save(saved));
        self.reset_result();
        self.visit(body)?;
        self.emit(Restore(saved));
        self.emit(Save(result));
        Ok(())
    }
}
