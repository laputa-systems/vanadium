//! Partial port of V8 src/interpreter/bytecode-generator.cc: missing generators, classes and async execution.

use super::*;

impl Compiler<'_> {
    pub(super) fn reference(&mut self, target: Id, load: bool) -> JsResult<super::super::Instruction> {
        Ok(match &self.program.node(target).kind {
            Kind::Identifier(name) => {
                self.code.arguments |= name == "arguments";
                let slot = self.name(name)?;
                if load { self.emit(Load(slot)); }
                Set(slot)
            }
            Kind::Member(object, key) => {
                let reg = self.reserve(2)?;
                self.visit(*object)?;
                self.emit(Save(reg));
                self.visit(*key)?;
                self.emit(CheckBase(reg));
                self.emit(ToKey);
                self.emit(Save(reg + 1));
                if load { self.emit(Get(reg)); }
                Put(reg)
            }
            Kind::Call(..) => {
                self.visit(target)?;
                self.emit(InvalidTarget);
                InvalidTarget
            }
            _ => InvalidTarget,
        })
    }

    pub(super) fn update(&mut self, target: Id, op: Op, prefix: bool) -> JsResult<()> {
        let store = self.reference(target, true)?;
        self.emit(Numeric);
        let previous = self.reserve(1)?;
        self.emit(Save(previous));
        self.emit(Unary(op));
        self.emit(store);
        if !prefix { self.emit(Restore(previous)); }
        Ok(())
    }

    pub(super) fn short_circuit(&mut self, op: Op) -> usize {
        if matches!(op, Op::Nullish | Op::NullishAssign) {
            let site = self.position();
            self.emit(BranchDefined(0));
            site
        } else { self.forward(Some(matches!(op, Op::Or | Op::OrAssign))) }
    }

    pub(super) fn assignment(&mut self, op: Op, target: Id, value: Id) -> JsResult<()> {
        if matches!(self.program.node(target).kind, Kind::ObjectPattern { .. } | Kind::ArrayPattern { .. }) {
            self.visit(value)?;
            return self.destructuring(target);
        }
        let store = self.reference(target, op != Op::Assign)?;
        if matches!(op, Op::AndAssign | Op::OrAssign | Op::NullishAssign) {
            let skip = self.short_circuit(op);
            self.visit(value)?;
            if let Set(name) = store && !self.program.node(target).is_parenthesized() { self.infer(value, name); }
            self.emit(store);
            self.bind(skip)?;
            return Ok(());
        }
        if op == Op::Assign {
            self.visit(value)?;
            if let Set(name) = store && !self.program.node(target).is_parenthesized() { self.infer(value, name); }
        }
        else {
            let reg = self.reserve(1)?;
            self.emit(Save(reg));
            self.visit(value)?;
            self.emit(Binary(match op {
                Op::AddAssign => Op::Add, Op::SubAssign => Op::Sub,
                Op::MulAssign => Op::Mul, Op::DivAssign => Op::Div,
                Op::RemAssign => Op::Rem, Op::PowAssign => Op::Pow,
                Op::BitOrAssign => Op::BitOr, Op::BitAndAssign => Op::BitAnd, Op::BitXorAssign => Op::BitXor,
                Op::ShlAssign => Op::Shl, Op::ShrAssign => Op::Shr, Op::UShrAssign => Op::UShr,
                _ => return Err(self.cx.unsupported("compound assignment")),
            }, reg));
        }
        self.emit(store);
        Ok(())
    }
}
