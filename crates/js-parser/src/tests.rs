use crate::{Binding, ClassElement, Error, ErrorKind, Goal, Id, Kind, Op, Program, parse};

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn program(src: &str, goal: Goal) -> Result<Program, Error> {
    parse(&units(src), goal, 48, |_, _| Err(ErrorKind::Unsupported("regexp")), || Ok(()))
}

fn script(src: &str) -> Program {
    program(src, Goal::Script).unwrap()
}

fn expression(p: &Program, i: usize) -> Id {
    let Kind::Expression(id) = p.node(p.body[i]).kind else { panic!("expression expected") };
    id
}

#[test]
fn first_script() {
    let p = script("print(1 + 2 * 3)");
    let Kind::Call(name, args) = &p.node(expression(&p, 0)).kind else { panic!() };
    assert!(matches!(&p.node(*name).kind, Kind::Identifier(n) if n == "print"));
    let Kind::Binary(Op::Add, lhs, rhs) = p.node(args[0]).kind else { panic!() };
    assert!(matches!(p.node(lhs).kind, Kind::Number(1.0)));
    assert!(matches!(p.node(rhs).kind, Kind::Binary(Op::Mul, _, _)));
    assert_eq!((p.node(lhs).start, p.node(rhs).end), (6, 15));
}

#[test]
fn function_scopes_and_ranges() {
    let source = "/* 😀 */ function f(x) { if (x) { var y = x; } return y; }\nf(1)";
    let p = script(source);
    let node = p.node(p.body[0]);
    let Kind::Function(f) = &node.kind else { panic!() };
    assert_eq!(&units(source)[node.start..node.end], units("function f(x) { if (x) { var y = x; } return y; }"));
    assert_eq!(p.scopes[0].bindings["f"], Binding::Function);
    let scope = &p.scopes[f.scope];
    assert_eq!(scope.parent, Some(0));
    assert_eq!(scope.bindings["x"], Binding::Parameter);
    assert_eq!(scope.bindings["y"], Binding::Var);
    assert!(matches!(p.node(f.body[1]).kind, Kind::Return(Some(_))));
    assert!(matches!(p.node(expression(&p, 1)).kind, Kind::Call(..)));
}

#[test]
fn throw_catch_finally_and_asi() {
    let p = script("try {throw new Error('x')} catch (e) { print(e.message) } finally { cleanup() }");
    let Kind::Try { body, catch: Some((Some(name), handler)), finally: Some(_) } = &p.node(p.body[0]).kind else { panic!() };
    let Kind::Block(list) = &p.node(*body).kind else { panic!() };
    assert!(matches!(p.node(list[0]).kind, Kind::Throw(_)));
    assert_eq!(p.scopes[p.node(*handler).scope].bindings[name], Binding::Catch);
    let p = script("function f(){return /*\n*/ x}");
    let Kind::Function(f) = &p.node(p.body[0]).kind else { panic!() };
    assert!(matches!(p.node(f.body[0]).kind, Kind::Return(None)));
    assert_eq!(f.body.len(), 2);
}

#[test]
fn literal_values_and_operators() {
    let p = script(r"'\uD800\u{1f642}';0xF_F;.125e+2;1_000n;a=b=c;2 ** 3 ** 4");
    assert!(matches!(&p.node(expression(&p, 0)).kind, Kind::String(s) if s == &[0xd800, 0xd83d, 0xde42]));
    assert!(matches!(p.node(expression(&p, 1)).kind, Kind::Number(255.0)));
    assert!(matches!(p.node(expression(&p, 2)).kind, Kind::Number(12.5)));
    assert!(matches!(&p.node(expression(&p, 3)).kind, Kind::BigInt(s) if s == &units("1000")));
    let Kind::Assign(Op::Assign, _, rhs) = p.node(expression(&p, 4)).kind else { panic!() };
    assert!(matches!(p.node(rhs).kind, Kind::Assign(Op::Assign, _, _)));
    let Kind::Binary(Op::Pow, _, rhs) = p.node(expression(&p, 5)).kind else { panic!() };
    assert!(matches!(p.node(rhs).kind, Kind::Binary(Op::Pow, _, _)));
}

#[test]
fn regexp_rescan_and_error_location() {
    let mut calls = 0;
    let src = units(r"a / b; /=a[\/]/gi.test(x)");
    let err = parse(&src, Goal::Script, 24, |body, flags| {
        calls += 1;
        assert_eq!(body, units(r"=a[\/]"));
        assert_eq!(flags, units("gi"));
        Err(ErrorKind::Syntax("bad pattern"))
    }, || Ok(())).unwrap_err();
    assert_eq!(calls, 1);
    assert_eq!(err.offset, 7);
    assert!(matches!(err.kind, ErrorKind::Syntax(_)));
}

#[test]
fn early_errors() {
    for src in [
        "return 1", "throw /*\n*/ 2", "try {}", "if(x) let y;", "const x;",
        "{ var x; let x; }", "let x; { var x; }", "function f(x){ const x=0 }",
        "function f(x,x){'use strict'}", "function f(eval){'use strict'}",
        "(a,a)=>a", "while(true){function f(){break}}", "1=2", "null++",
        "a ?? b || c", "a && b ?? c", "a ?? b && c", "-x ** y", "1e+",
        "1__1", "0b2", "0x", "0_0", "1.2n", "({__proto__:1,__proto__:2})",
        "switch(x){default: default:}", "'use strict'; delete x", "'use strict'; eval=1",
    ] {
        let result = program(src, Goal::Script);
        assert!(matches!(result, Err(Error { kind: ErrorKind::Syntax(_), .. })), "{src}: {result:?}");
    }
}

#[test]
fn strict_modes_and_valid_shadowing() {
    assert!(!script(r"'use\x20strict'; var eval;").strict);
    assert!(script("'x'; 'use strict';").strict);
    assert!(!script("function f(){'use strict';} var eval;").strict);
    assert!(program("var eval", Goal::Strict).is_err());
    assert!(program("var await", Goal::Module).is_err());
    assert!(program("var await", Goal::Strict).is_ok());
    assert!(program("function f(){} function f(){}", Goal::Module).is_err());
    script("var x; {let x;} function f(x,x) { var x; } (x ?? y) || z; (-x) ** y");
}

#[test]
fn loops_switch_and_calls() {
    let p = script("for (var i=0;i<a.length;i++){switch(a[i]){case 0:continue; default:break;}}");
    let Kind::For { body, .. } = p.node(p.body[0]).kind else { panic!() };
    let Kind::Block(list) = &p.node(body).kind else { panic!() };
    let Kind::Switch(_, cases) = &p.node(list[0]).kind else { panic!() };
    assert_eq!(cases.len(), 2);
    assert!(cases[1].test.is_none());
    script("a.b = function(x){ if(!x) throw new Error(); return x ? this.v : null; }; a.b(1);");
    script("const f = (x, y) => [x,, {y, [x]: y}];");
    let spread = script("f(1, ...[...values])");
    let Kind::Call(_, args) = &spread.node(expression(&spread, 0)).kind else { panic!() };
    assert!(matches!(spread.node(args[1]).kind, Kind::Spread(_)));
    script("for (const x of a) { for (var key in x) { use(x[key]); } }");
    script("for (a.b in o) {} for(let i=('a' in b);i;i--) {}");
    script("({ get() {}, get x() { return this.v }, set x(v) { this.v=v }, [k](x) { return x } })");
    for invalid in ["for (let x,y of z) {}", "({get a(x){}})", "({set a(){}})", "({a(x,x){}})"] {
        assert!(matches!(program(invalid, Goal::Script), Err(Error { kind: ErrorKind::Syntax(_), .. })));
    }
}

#[test]
fn resource_bounds_and_cancellation() {
    for prefix in ["(", "f(", "if (x)", "function f() {", "({x:", "async function f() {"] {
        let src = units(&prefix.repeat(1000));
        for depth in [1, usize::MAX] {
            assert_eq!(parse(&src, Goal::Script, depth, |_, _| Ok(()), || Ok(())).unwrap_err().kind, ErrorKind::Limit);
        }
    }
    let src = units(&format!("/*{}*/", " ".repeat(1024)));
    let mut polls = 0;
    let err = parse(&src, Goal::Script, 48, |_, _| Ok(()), || {
        polls += 1;
        if polls == 2 { Err(ErrorKind::Stopped) } else { Ok(()) }
    }).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Stopped);
    assert_eq!(err.offset, 256);
    drop(script(&format!("{}1", "1+".repeat(20_000))));
}

#[test]
fn nested_template_and_suspension_contexts() {
    let p = script("async function* produce(v){ yield* await v; yield; } `a${`b${x}`}c`");
    let Kind::Function(f) = &p.node(p.body[0]).kind else { panic!() };
    assert!(f.flavor.is_generator() && f.flavor.is_async());
    let Kind::Expression(id) = p.node(f.body[0]).kind else { panic!() };
    let Kind::Yield { delegate: true, value: Some(arg) } = p.node(id).kind else { panic!() };
    assert!(matches!(p.node(arg).kind, Kind::Await(_)));
    let Kind::Template { strings, expressions } = &p.node(expression(&p, 1)).kind else { panic!() };
    assert_eq!(strings, &[units("a"), units("c")]);
    assert!(matches!(&p.node(expressions[0]).kind, Kind::Template { strings, .. } if strings[0] == units("b")));
    assert!(program("await f()", Goal::Module).is_ok());
    assert!(program("async function f(await){}", Goal::Script).is_err());
    assert!(program("function* f(yield){}", Goal::Script).is_err());
    assert!(program("`x${a", Goal::Script).is_err());
}

#[test]
fn parameters_track_defaults_rest_and_scope() {
    let p = script("function f(a,b=a,...tail){return b} function g(a,a){}");
    let Kind::Function(f) = &p.node(p.body[0]).kind else { panic!() };
    assert!(!f.has_simple_parameters());
    assert!(f.rest);
    assert_eq!(f.params, ["a", "b", "tail"]);
    let &[(1, default)] = f.defaults.as_slice() else { panic!() };
    assert!(matches!(&p.node(default).kind, Kind::Identifier(n) if n == "a"));
    assert_eq!(p.node(default).scope, f.scope);
    assert_eq!(p.scopes[f.scope].bindings["tail"], Binding::Parameter);
    let Kind::Function(g) = &p.node(p.body[1]).kind else { panic!() };
    assert!(g.has_simple_parameters());
    script("({m(a=1,...tail){return tail;},set x(a=1){}})");
}

#[test]
fn bindings_preserve_properties_initializers_and_elisions() {
    let p = script("let a, {b=0, [k]: [,c,...d], ...rest}=v, e=2;");
    let Kind::PatternDeclaration(Binding::Let, decls) = &p.node(p.body[0]).kind else { panic!() };
    assert_eq!(decls.len(), 3);
    let (crate::BindingTarget::Pattern(id), Some(_)) = decls[1] else { panic!() };
    let Kind::ObjectPattern { properties, rest: Some(_) } = &p.node(id).kind else { panic!() };
    assert!(matches!(p.node(properties[0].target).kind, Kind::BindingDefault { .. }));
    assert!(properties[1].computed);
    let Kind::ArrayPattern { elements, rest: Some(_) } = &p.node(properties[1].target).kind else { panic!() };
    assert!(matches!(elements.as_slice(), [None, Some(_)]));
    let bindings = &p.scopes[0].bindings;
    for name in ["a", "b", "c", "d", "e", "rest"] {
        assert_eq!(bindings[name], Binding::Let);
    }
    assert!(!bindings.contains_key("k"));
    let p = script("for (const {key, aliases=[]} of records) { use(key) }");
    let Kind::ForOf { init, .. } = p.node(p.body[0]).kind else { panic!() };
    assert_eq!(p.scopes[p.node(init).scope].bindings["aliases"], Binding::Const);
    assert!(p.scopes[0].bindings.is_empty());
}

#[test]
fn tagged_template_preserves_raw_and_invalid_escapes() {
    let p = script("tag`a\\n${x}\\u{z}${y}b\r\nc`");
    let Kind::TaggedTemplate { tag, raw, cooked, expressions } = &p.node(expression(&p, 0)).kind else { panic!() };
    assert!(matches!(&p.node(*tag).kind, Kind::Identifier(n) if n == "tag"));
    assert_eq!(raw, &[units("a\\n"), units("\\u{z}"), units("b\nc")]);
    assert_eq!(cooked, &[Some(units("a\n")), None, Some(units("b\nc"))]);
    assert_eq!(expressions.len(), 2);
    script("obj.tag`x${other`y`}`(fn)");
}

#[test]
fn class_and_literal_property_forms() {
    let p = script("class C extends Base {constructor(...args){super(...args)} static get [k](){return this}}");
    let Kind::Class { elements, extends: Some(_), declaration: true, .. } = &p.node(p.body[0]).kind else { panic!() };
    let [ClassElement::Method(ctor), ClassElement::Method(getter)] = elements.as_slice() else { panic!() };
    assert!(!ctor.is_static);
    let Kind::Function(ctor) = &p.node(ctor.function).kind else { panic!() };
    assert!(ctor.strict && ctor.rest);
    let Kind::Expression(call) = p.node(ctor.body[0]).kind else { panic!() };
    let Kind::Call(callee, _) = p.node(call).kind else { panic!() };
    assert!(matches!(p.node(callee).kind, Kind::Super));
    assert!(getter.is_static && getter.computed);
    assert!(!p.strict);
    let p = script("({ '__proto__': x, ['__proto__']: y, __proto__, __proto__(){} })");
    let Kind::Object(props) = &p.node(expression(&p, 0)).kind else { panic!() };
    assert_eq!(props.iter().map(|(k, _)| p.node(*k).is_proto_setter()).collect::<Vec<_>>(),
        [true, false, false, false]);
}

#[test]
fn reject_bad_parameters_patterns_and_super_calls() {
    for src in [
        "function f(...a,){}", "function f(...a=1){}", "function f(...a,b){}",
        "function f(a,a=1){}", "function f(...a){'use strict'}", "function f(a=1){'use strict'}",
        "async function f(a=await x){}", "function* f(a=yield x){}", "({set x(...a){}})",
        "let {x,x}=obj", "let {x}", "const [x,...a,b] = values", "let {...x,}=obj",
        "let {a:{b}}=x;var b;", "for(const {x}=obj of arr){}", "let [x=]=arr",
        "`\\u{z}`", "`\\x`", "super()", "class C { constructor(){super()} }",
        "class C extends D {f(){super()}}", "class C {constructor(){} constructor(){}}",
        "class C {static prototype(){}}", "class C {get constructor(){}}",
        "class C extends D { constructor(){function f(){super()}} }",
    ] {
        let result = program(src, Goal::Script);
        assert!(matches!(result, Err(Error { kind: ErrorKind::Syntax(_), .. })), "{src}: {result:?}");
    }
}

fn reject(src: &str, goal: Goal) {
    let result = program(src, goal);
    assert!(matches!(result, Err(Error { kind: ErrorKind::Syntax(_), .. })), "{src}: {result:?}");
}

#[test]
fn annex_b_statement_boundaries() {
    for goal in [Goal::Script, Goal::Strict] {
        for src in ["if(x) async function f(){}", "if(x) async function* f(){}",
            "if(x) y(); else async function f(){}", "if(x) y(); else async function* f(){}"] {
            reject(src, goal);
        }
    }
    script("if(x) function f(){} else function g(){} label: function h(){}");
    script("if(false) let\nx=1; if(false) let\n{}");
    script("with (x) { debugger; }");
    reject("if(x) function f(){}", Goal::Strict);
    reject("if(x) function* f(){}", Goal::Script);
    reject("if(x) l: function f(){}", Goal::Script);
    reject("with (x) {}", Goal::Strict);
    reject("if(false) let\n[x]=arr", Goal::Script);
}

#[test]
fn labels_are_scoped_to_the_iteration_and_function() {
    let p = script("a:b:while(x){continue a; break b;}");
    let Kind::Label(name, nested) = &p.node(p.body[0]).kind else { panic!() };
    assert_eq!(name, "a");
    assert!(matches!(&p.node(*nested).kind, Kind::Label(s, _) if s == "b"));
    script("L:{break L;} L:{break L;}");
    for src in ["a:{continue a;}", "a:a:while(x){}", "a:{function f(){break a;}}", "break missing;"] {
        reject(src, Goal::Script);
    }
}

#[test]
fn annex_b_call_lvalues_and_loop_initializers() {
    for src in ["f()=v", "f()+=v", "++f()", "f()--", "for(f() of a) {}", "for(f() in a) {}",
        "for(var k=side() in obj) {}"] {
        script(src);
        reject(src, Goal::Strict);
    }
    for src in ["f()??=1", "f()&&=2", "f()||=3", "for(let k=1 in obj) {}", "for(var x=1 of a){}",
        "for await (x of a){}", "async function f(){for await(x in a){}}"] {
        reject(src, Goal::Script);
    }
    script("async function f(){for await(const x of a) {}}");
}

#[test]
fn decimal_escapes_follow_directive_and_template_context() {
    let p = script(r"'\07\377\400\8\9';");
    assert!(matches!(&p.node(expression(&p, 0)).kind, Kind::String(v) if v == &[7, 255, 32, 48, 56, 57]));
    script(r"`${'\07'}`");
    reject(r"`${'\07'}`", Goal::Strict);
    reject(r"'\7';'use strict';", Goal::Script);
    reject(r"function f(){'use strict';'\8';}", Goal::Script);
    reject(r"`\07`", Goal::Script);
}

#[test]
fn private_names_and_optional_chains() {
    let p = script("class C {m(){return this.#field ??= obj?.a.b?.(x)} #field; get #a(){} set #a(v){} }");
    let Kind::Class { elements, .. } = &p.node(p.body[0]).kind else { panic!() };
    let [ClassElement::Method(_), ClassElement::Field(field), ClassElement::Method(_), ClassElement::Method(_)] =
        elements.as_slice() else { panic!() };
    assert!(matches!(&p.node(field.key).kind, Kind::PrivateName(s) if s == "field"));
    let p = script("obj?.a.b?.(x) ?? fallback; (obj?.a).b;");
    let Kind::Binary(Op::Nullish, left, _) = p.node(expression(&p, 0)).kind else { panic!() };
    let Kind::Chain(chain) = p.node(left).kind else { panic!() };
    assert!(matches!(p.node(chain).kind, Kind::OptionalCall(..)));
    assert!(matches!(p.node(expression(&p, 1)).kind, Kind::Member(..)));
    script("class C { #x; m(){return class D { n(o){ return o.#x } }} }");
    for src in ["class C { #a; #a }", "class C {m(){return this.#a}}", "obj.#x",
        "class C { get #a(){} static set #a(x){} }", "class C { #constructor; }",
        "class C { #a; m(){delete this.#a} }", "a?.b.c = v", "++a?.b", "a?.b`x`", "new a?.b()"] {
        reject(src, Goal::Script);
    }
}

#[test]
fn objects_patterns_and_non_simple_parameters() {
    let p = script("({a,...src,b}); ({x=1, [k]:[o.v,...tail],...rest}=v)");
    let Kind::ObjectWithSpread(props) = &p.node(expression(&p, 0)).kind else { panic!() };
    assert!(matches!(props.as_slice(), [crate::ObjectProperty::Pair(..), crate::ObjectProperty::Spread(_), crate::ObjectProperty::Pair(..)]));
    let Kind::Assign(_, target, _) = p.node(expression(&p, 1)).kind else { panic!() };
    let Kind::ObjectPattern { properties, rest: Some(_) } = &p.node(target).kind else { panic!() };
    assert!(matches!(p.node(properties[0].target).kind, Kind::BindingDefault { .. }));
    assert!(properties[1].computed);
    let p = script("function f(a,[b],{x:c}=o,d){}");
    let Kind::Function(f) = &p.node(p.body[0]).kind else { panic!() };
    assert!(!f.has_simple_parameters());
    assert_eq!(f.params, ["a", "d"]);
    assert!(matches!(f.patterns.as_slice(), [(1, _), (2, _)]));
    assert!(matches!(f.defaults.as_slice(), [(2, _)]));
    for name in ["a", "b", "c", "d"] {
        assert_eq!(p.scopes[f.scope].bindings[name], Binding::Parameter);
    }
    script("try{}catch([err]){log(err)}; (a=1)=>a; ({async f(){await x}, *g(){yield x}})");
    for src in ["({x=1})", "({m(){}}=obj)", "([x])=a", "[...a,b]=v", "[...a,]=v", "({ ...a, }=o)",
        "function f([a],a){}", "function f({a},[a]){}", "try{}catch([x]){let x}"] {
        reject(src, Goal::Script);
    }
}

#[test]
fn meta_property_context() {
    script("function f(){return ()=>new.target} async ()=>{}");
    reject("new.target", Goal::Script);
    reject("import.meta", Goal::Script);
    assert!(program("import.meta?.p(); import('x')?.q", Goal::Module).is_ok());
}

#[test]
fn assignment_name_inference_sees_only_grouping_around_the_target() {
    for op in ["=", "??=", "&&=", "||="] {
        for (target, grouped) in [("a", false), ("(a)", true), ("((/*x*/a))", true)] {
            let src = format!("({target} {op} function(){{}})");
            let p = script(&src);
            let assignment = p.node(expression(&p, 0));
            assert!(assignment.is_parenthesized());
            let Kind::Assign(actual, lhs, rhs) = assignment.kind else { panic!() };
            assert_eq!(actual.as_str(), op);
            let node = p.node(lhs);
            assert!(matches!(&node.kind, Kind::Identifier(name) if name == "a"));
            assert_eq!(node.is_parenthesized(), grouped, "{src}");
            assert_eq!(&units(&src)[node.start..node.end], units("a"));
            assert!(!p.node(rhs).is_parenthesized());
        }
    }
    let p = script("(obj).key ||= value; (obj.key) ||= value");
    for (i, grouped) in [(0, false), (1, true)] {
        let Kind::Assign(_, target, _) = p.node(expression(&p, i)).kind else { panic!() };
        let Kind::Member(base, _) = p.node(target).kind else { panic!() };
        assert_eq!(p.node(target).is_parenthesized(), grouped);
        assert_eq!(p.node(base).is_parenthesized(), !grouped);
    }
}

#[test]
fn grouping_does_not_make_an_invalid_target_assignable() {
    for src in ["(a,b) ||= 1", "(a+b) = 1", "(obj?.p) &&= 1", "({x})=o", "for (([x]) in o) {}",
        "((x))=>x", "async ((x))=>x", "async ((x)=1)=>x", "(async)(x)=>x"] {
        reject(src, Goal::Script);
    }
    script("({x}=o); for ((x) in o) {} (a)++; async (x=1)=>x");
}

#[test]
fn sloppy_for_in_retains_the_initializer_separately_from_the_enumerand() {
    let src = "for (var a = (++effects, -1) in stored = a, {b: 2}) {}";
    let p = script(src);
    let Kind::ForIn { init, value, .. } = p.node(p.body[0]).kind else { panic!() };
    let Kind::Declaration(Binding::Var, names) = &p.node(init).kind else { panic!() };
    let [(name, Some(initializer))] = names.as_slice() else { panic!() };
    assert_eq!(name, "a");
    let initializer = p.node(*initializer);
    assert!(initializer.is_parenthesized());
    let Kind::Binary(Op::Comma, effect, _) = initializer.kind else { panic!() };
    assert!(matches!(p.node(effect).kind, Kind::Update { op: Op::Increment, prefix: true, .. }));
    let Kind::Binary(Op::Comma, store, _) = p.node(value).kind else { panic!() };
    assert!(matches!(p.node(store).kind, Kind::Assign(Op::Assign, _, _)));
    assert!(p.node(init).end < p.node(value).start);
    reject(src, Goal::Strict);
}

#[test]
fn operator_tokens_preserve_precedence_and_longest_match() {
    let p = script("a >>>= b >>> c >> d; x **= y ** z * k; a !== b != c; a?.4:.5");
    let Kind::Assign(Op::UShrAssign, _, shifted) = p.node(expression(&p, 0)).kind else { panic!() };
    let Kind::Binary(Op::Shr, lhs, _) = p.node(shifted).kind else { panic!() };
    assert!(matches!(p.node(lhs).kind, Kind::Binary(Op::UShr, _, _)));
    let Kind::Assign(Op::PowAssign, _, product) = p.node(expression(&p, 1)).kind else { panic!() };
    let Kind::Binary(Op::Mul, lhs, _) = p.node(product).kind else { panic!() };
    assert!(matches!(p.node(lhs).kind, Kind::Binary(Op::Pow, _, _)));
    let Kind::Binary(Op::Ne, lhs, _) = p.node(expression(&p, 2)).kind else { panic!() };
    assert!(matches!(p.node(lhs).kind, Kind::Binary(Op::StrictNe, _, _)));
    let Kind::Conditional(_, consequent, _) = p.node(expression(&p, 3)).kind else { panic!() };
    assert!(matches!(p.node(consequent).kind, Kind::Number(0.4)));
    reject("a >>>= = b", Goal::Script);
}

#[test]
fn word_operators_stay_names_in_property_positions() {
    let p = script("typeof o.in instanceof C; key in o; ({delete: 1, void: 2, instanceof: 3})");
    let Kind::Binary(Op::InstanceOf, lhs, _) = p.node(expression(&p, 0)).kind else { panic!() };
    let Kind::Unary(Op::TypeOf, member) = p.node(lhs).kind else { panic!() };
    let Kind::Member(_, key) = p.node(member).kind else { panic!() };
    assert!(matches!(&p.node(key).kind, Kind::String(s) if s == &units("in")));
    assert!(matches!(p.node(expression(&p, 1)).kind, Kind::Binary(Op::In, _, _)));
    assert!(matches!(&p.node(expression(&p, 2)).kind, Kind::Object(props) if props.len() == 3));
    reject("let instanceof = 1", Goal::Script);
    reject("const void = 2", Goal::Script);
}

#[test]
fn malformed_identifier_escapes_are_syntax_errors() {
    for fragment in [
        r"\", r"a\", r"\u", r"b\u0", r"\u12x4", r"\u{}", r"\u{41", r"\u{110000}",
        r"\uD800", r"\u{a0}", r"\x61", r"\u0030", r"a\u002d", r"a\u005c", r"o.\u0030",
        r"for (var name\", r"for (name in \", r"for (; test; 5\", r"for (; test; a\",
    ] {
        reject(fragment, Goal::Script);
        reject(&format!("function f() {{\n{fragment}\n}}"), Goal::Script);
    }
    for src in [r"\u03b1", r"a\u{3b1}", "α", "aα"] {
        assert!(matches!(program(src, Goal::Script), Err(Error { kind: ErrorKind::Unsupported(_), .. })), "{src}");
    }
}

#[test]
fn escaped_identifiers_decode_without_changing_source_ranges() {
    let src = r"let \u0061\u{000031} = 1; a\u0031; \u0024\u005f";
    let p = script(src);
    assert_eq!(p.scopes[0].bindings["a1"], Binding::Let);
    let node = p.node(expression(&p, 1));
    assert!(matches!(&node.kind, Kind::Identifier(name) if name == "a1"));
    assert_eq!(&units(src)[node.start..node.end], units(r"a\u0031"));
    assert!(matches!(&p.node(expression(&p, 2)).kind, Kind::Identifier(name) if name == "$_"));
    script(r"class C { #\u0061; get x() { return this.#a } }");
    script(r"\u006cabel: { break label; }");
    reject(r"let a; let \u0061;", Goal::Script);
    reject(r"class C { #a; #\u{61} }", Goal::Script);
}

#[test]
fn escaped_keywords_are_names_only_in_identifier_name_positions() {
    for src in [
        r"var thi\u0073", r"\u0069f (x) {}", r"\u0074rue", r"x \u0069n obj",
        r"var \u{73}witch", r"\u006eull: {}", r"({\u0069f})", r"\u0061sync () => {}",
        r"({ g\u0065t x() {} })", r"async function f() { \u0061wait }",
    ] {
        reject(src, Goal::Script);
    }
    reject(r"var \u0065val", Goal::Strict);
    reject(r"var \u0061wait", Goal::Module);
    script(r"var \u0061sync; \u0061sync(); ({ g\u0065t() {} })");
    let p = script(r"({ \u0069f: 1, \u0069n: 2 }).\u0069f");
    let Kind::Member(_, key) = p.node(expression(&p, 0)).kind else { panic!() };
    assert!(matches!(&p.node(key).kind, Kind::String(s) if s == &units("if")));
}

#[test]
fn arrow_cover_preserves_parameter_positions_and_binding_scope() {
    let p = script("({x: [y = 1], z = 2, ...obj}, a = y, ...[b]) => a; async v => await v");
    let Kind::Function(f) = &p.node(expression(&p, 0)).kind else { panic!() };
    assert!(f.arrow && f.rest && !f.has_simple_parameters());
    assert_eq!(f.params, ["a"]);
    assert!(matches!(f.patterns.as_slice(), [(0, _), (2, _)]));
    assert!(matches!(f.defaults.as_slice(), [(1, _)]));
    assert!(matches!(p.node(f.patterns[0].1).kind, Kind::ObjectPattern { rest: Some(_), .. }));
    assert!(matches!(p.node(f.patterns[1].1).kind, Kind::ArrayPattern { .. }));
    for name in ["y", "z", "obj", "a", "b"] {
        assert_eq!(p.scopes[f.scope].bindings[name], Binding::Parameter);
    }
    assert!(p.scopes[0].bindings.is_empty());
    let Kind::Function(f) = &p.node(expression(&p, 1)).kind else { panic!() };
    assert!(f.arrow && f.flavor.is_async());
    script("async ([a] = [], {x: {b}} = {},) => a + b");
    script("f(...xs,); async(...xs,); (x, y); async\nx => x");
}

#[test]
fn arrow_bindings_are_stricter_than_assignment_targets() {
    for src in [
        "([a.b]) => a", "({x: a.b}) => a", "([f()]) => a", "([a], a) => a",
        "({a}, [a]) => a", "({x: (a)}) => a", "([(a) = 0]) => a", "({x}) => {let x}",
        "({x}) => {'use strict'}", "(...a,) => 0", "async (...a,) => 0", "(...a, b) => 0",
        "([a, ...b,]) => a", "({ ...a, b }) => 0", "(...x)", "...x => x", "({x = 1})",
        "async await => 1", "async ({await}) => 1", "async (a = await) => 1",
        "async (a = (await) => 1) => 1", "function* g() { ([a = yield 1]) => a }",
        "async function f() { (a = await v) => a }", "async x\n=> 0",
    ] {
        reject(src, Goal::Script);
    }
    script("([a.b] = arr); ({x: a.b} = obj)");
    script("function* g() { yield 1; ([a = function*(){ yield 2 }]) => a }");
    script("async (x = function(){ return await }) => x");
}

#[test]
fn html_comments_depend_on_goal_and_line_start() {
    script("<!-- ignore\nx(); <!-- inline\n/*\n*/--> close\ny();");
    program("  --> ignore\r\nx();", Goal::Strict).unwrap();
    let p = script("a-->b");
    assert!(matches!(p.node(expression(&p, 0)).kind, Kind::Binary(Op::Gt, ..)));
    reject("x(); --> inline", Goal::Script);
    reject("<!-- ignore\nx();", Goal::Module);
    reject(" --> ignore\nx();", Goal::Module);
}

#[test]
fn latin_one_identifier_start_and_continuation() {
    let p = script(r"let µs, pµs, é·ñ, ª, º, ÿ; \u00b5s; p\u{b5}s");
    assert_eq!(p.scopes[0].bindings["é·ñ"], Binding::Let);
    assert!(matches!(&p.node(expression(&p, 1)).kind, Kind::Identifier(name) if name == "µs"));
    assert!(matches!(&p.node(expression(&p, 2)).kind, Kind::Identifier(name) if name == "pµs"));
    for src in ["let ·x", r"let \u00b7x", "x×y", "÷", "1é", r"let ÿ, \u00ff"] {
        reject(src, Goal::Script);
    }
}

#[test]
fn private_in_requires_a_declared_private_name_and_relational_context() {
    script("class C { check(v) { return #x in v && #x in (v.a || v) } #x }");
    for src in [
        "#x in v", "class C { m(v){ return #y in v } #x }",
        "class C { #x; m(v){ return #x } }", "class C { #x; m(v){ return !#x in v } }",
        "class C { #x; m(v){ return v + #x in v } }", "class C { #x; m(v){ for (#x in v); } }",
    ] {
        reject(src, Goal::Script);
    }
}

#[test]
fn context_sensitive_binding_and_property_names() {
    script("async function await(){} function* yield(){} function* g(){ (function yield(){}) }");
    script("async function f(){ return class { x = await; } }");
    script("({ 1n: 1, async 2n(){} }); class C { get\n*g(){} set\n*h(){} 128n; }");
    script("let = 1; for (let in obj); for (let = 3;;) break;");
    script("{function f(){} function f(){}}");
    script("({__proto__: a, __proto__: b} = source)");
    for src in [
        "(async function await(){})", "(function* yield(){})", "async function f(){function await(){}}",
        "function* g(){ yield\n* 1 }", "async function f(){return class { x = await 1 }}",
        "class C { get *g(){} }", "{function f(){} function* f(){}}",
        "{async function f(){} function f(){}}", "{function f(){} let f}",
        "({__proto__: a, __proto__: b})",
    ] {
        reject(src, Goal::Script);
    }
    reject("for (let in obj);", Goal::Strict);
    reject("{function f(){} function f(){}}", Goal::Strict);
    reject("class C { x = await 1 }", Goal::Module);
}

#[test]
fn class_field_arguments_follows_lexical_function_boundaries() {
    for src in [
        "class C { x = arguments }", r"class C { #x = \u0061rguments }",
        "class C { static x = () => async () => typeof arguments }",
        "class C { x = (a = arguments) => a }",
        "class C { x = ({arguments}) }", "class C { x = ({[arguments]: 1}) }",
        "class C { x = class { [arguments]() {} } }",
        "class C { x = [function(){return arguments}, arguments] }",
    ] {
        reject(src, Goal::Script);
    }
    script("function f(){return class C { [arguments[0]] = 1; x = this.arguments; arguments; }}");
    script("class C { x = ({arguments: 1, f(){return arguments}}); y = function(a = arguments){return () => arguments} }");
    script("class C { x = () => ({arguments: this.arguments}); m(){return arguments} }");
}

#[test]
fn dynamic_import_is_a_call_not_a_constructor_operand() {
    for src in ["new import('x')", "new import('x').default()", "async () => await new import('x')"] {
        reject(src, Goal::Script);
        reject(src, Goal::Module);
    }
    script("import('x').then(f); new (import('x').default)(); new obj.import('x')");
    program("new import.meta.C(); new (import('x'))", Goal::Module).unwrap();
}

#[test]
fn for_of_restricts_the_bare_async_token() {
    reject("for (async of xs);", Goal::Script);
    reject("for (async\nof xs);", Goal::Strict);
    script("for (async in obj); for (async.x of xs); for (obj.async of xs);");
    script(r"for ((async) of xs); for (\u0061sync of xs); for (let async of xs);");
    script("async function f(){ for await (async of xs); }");
    script("for (async of => of; false;);");
}

#[test]
fn resource_declarations_preserve_disposal_mode_scope_and_initializers() {
    let p = program("using a = open(), b = null; await using c = acquire();", Goal::Module).unwrap();
    let Kind::ResourceDeclaration { asynchronous: false, bindings } = &p.node(p.body[0]).kind else { panic!() };
    let [(a, Some(open)), (b, Some(null))] = bindings.as_slice() else { panic!() };
    assert_eq!(a, "a");
    assert_eq!(b, "b");
    assert!(matches!(p.node(*open).kind, Kind::Call(..)));
    assert!(matches!(p.node(*null).kind, Kind::Null));
    let Kind::ResourceDeclaration { asynchronous: true, bindings } = &p.node(p.body[1]).kind else { panic!() };
    assert!(matches!(bindings.as_slice(), [(name, Some(_))] if name == "c"));
    for name in ["a", "b", "c"] {
        assert_eq!(p.scopes[0].bindings[name], Binding::Const);
    }
    script("function f(){ using using = null; { using using = null; } }");
    script("async function* g(){ await using x = await open(); yield x }");
    script("switch (x) {case 1: {using y = null;}}");
}

#[test]
fn resource_loop_bindings_are_distinct_from_assignment_targets() {
    let p = program("for (using of xs); for (using of = null;;) break; for (await using of of xs); for await (using x of xs);", Goal::Module).unwrap();
    let Kind::ForOf { init, .. } = p.node(p.body[0]).kind else { panic!() };
    assert!(matches!(&p.node(init).kind, Kind::Identifier(name) if name == "using"));
    let Kind::For { init: Some(init), .. } = p.node(p.body[1]).kind else { panic!() };
    let Kind::ResourceDeclaration { asynchronous: false, bindings } = &p.node(init).kind else { panic!() };
    assert!(matches!(bindings.as_slice(), [(name, Some(_))] if name == "of"));
    let Kind::ForOf { init, .. } = p.node(p.body[2]).kind else { panic!() };
    let Kind::ResourceDeclaration { asynchronous: true, bindings } = &p.node(init).kind else { panic!() };
    assert!(matches!(bindings.as_slice(), [(name, None)] if name == "of"));
    let Kind::ForAwaitOf { init, .. } = p.node(p.body[3]).kind else { panic!() };
    let Kind::ResourceDeclaration { asynchronous: false, bindings } = &p.node(init).kind else { panic!() };
    assert!(matches!(bindings.as_slice(), [(name, None)] if name == "x"));
    assert_eq!(p.scopes[p.node(init).scope].bindings["x"], Binding::Const);
    assert!(p.scopes[0].bindings.is_empty());
    script("for (using in obj); for (using of of[0]); for (using[x] of xs);");
    script("async function f(){for await (await using x of xs);}");
}

#[test]
fn resource_keywords_remain_contextual_across_line_breaks_and_member_access() {
    let p = script("{ using\nx = null; using[x] = null; using in obj; using instanceof C; using(); }");
    let Kind::Block(body) = &p.node(p.body[0]).kind else { panic!() };
    assert_eq!(body.len(), 6);
    assert!(body.iter().all(|&id| matches!(p.node(id).kind, Kind::Expression(_))));
    script("async function f(){await using/*\n*/x = null; await using[x];}");
    script("using: { break using; } const o = { using, using() {} };");
    script(r"{ using \u0061 = null; }");
}

#[test]
fn reject_illegal_resource_declarations() {
    for src in [
        "using x = null", "await using x = null", "{ await using x = null }",
        "if (ok) using x = null;", "label: using x = null;", "while (ok) using x = null;",
        "switch (x) {default: using y = null;}", "{using x}", "{using x = null, y}",
        "{using x, y = null}", "{using x = null, x = null}", "{using x = null; var x}",
        "{using x = null; let x}", "{using let = null}", "{using {} = obj}",
        "{using x = obj, [y] = arr}", "{using x = obj, {y} = other}",
        "for (using x in obj);", "for (using x = null of xs);", "for (using x, y of xs);",
        "for (using x;;);", "for (using\nx of xs);", "for (using let of xs);",
        "async function f(){await\nusing x = obj}", "async function f(){await using await = obj}",
        "async function f(){function g(){await using x = obj}}", r"{\u0075sing x = null}",
        r"async function f(){await \u0075sing x = null}",
    ] {
        reject(src, Goal::Script);
    }
    reject("function f(){await using x = null}", Goal::Module);
    reject("for (await using x in obj);", Goal::Module);
    reject("switch(x){case 1: await using x = null;}", Goal::Module);
}

#[test]
fn class_elements_keep_source_order_and_static_scopes() {
    let src = "class C { static a = 1; static { { var x; } let y; } m(){} static\n{ var x; using y = null; } #z; }";
    let p = script(src);
    let class = p.node(p.body[0]);
    let Kind::Class { elements, .. } = &class.kind else { panic!() };
    let [
        ClassElement::Field(a), ClassElement::StaticBlock(first), ClassElement::Method(m),
        ClassElement::StaticBlock(second), ClassElement::Field(z),
    ] = elements.as_slice() else { panic!() };
    assert!(a.is_static && !m.is_static && !z.is_static);
    let first = p.node(*first);
    let second = p.node(*second);
    assert_eq!(&units(src)[first.start..first.end], units("static { { var x; } let y; }"));
    assert_ne!(first.scope, second.scope);
    for block in [first, second] {
        assert_eq!(p.scopes[block.scope].parent, Some(class.scope));
        assert_eq!(p.scopes[block.scope].bindings["x"], Binding::Var);
    }
    assert_eq!(p.scopes[first.scope].bindings["y"], Binding::Let);
    assert_eq!(p.scopes[second.scope].bindings["y"], Binding::Const);
    assert!(!p.scopes[class.scope].bindings.contains_key("x"));
    assert!(!p.scopes[0].bindings.contains_key("x"));
    let Kind::Block(body) = &second.kind else { panic!() };
    assert!(matches!(p.node(body[1]).kind, Kind::ResourceDeclaration { asynchronous: false, .. }));
}

#[test]
fn static_blocks_reset_control_flow_and_restore_enclosing_contexts() {
    script("class C extends B { static { this.#x = super.value; new.target; } static #x; static {} }");
    script("class C { static; static(){} static { loop: for (;;) { break loop; } } }");
    script("async function f(){ outer: while (1) { class C {static {outer: while (1) break outer;}} await p; break outer; } return arguments }");
    script("class C { static { (() => {let await; return await}); (function await(await){return arguments}); } }");
    script("class C { static { ({arguments: 1, await: 2, m(){return arguments}}); async function f(){await p} } }");
    script("function* g(){class C {static {function* f(){yield 1}}} yield 2}");
    for src in [
        "function f(){ class C { static { {return;} } } }",
        "while (1) { class C {static {break;}} }",
        "outer: while (1) { class C {static {continue outer;}} }",
        "switch (x) {case 1: class C {static {break;}}}",
        "class C {static {let x; {var x;}}}", "class C {static {var x; const x = 1}}",
        "class C {static {super()}}", "class C {static {this.#missing}}",
        "class C {static {arguments}}", "class C {static {() => ({arguments})}}",
        "class C {static {function f(){} arguments}}", "class C {static {await;}}",
        "class C {static {(p = await) => p}}", "class C {static {function await(){}}}",
        "class C {static {await using x = null}}", "class C {static {using await = null}}",
        "async function f(){class C {static {await p}}}",
        "function* g(){class C {static {yield 1}}}",
        "class C {static {with(obj){}}}", r"class C {st\u0061tic {}}",
    ] {
        reject(src, Goal::Script);
    }
    reject("class C {static {for await (const x of y);}}", Goal::Module);
}

#[test]
fn nested_calls_preserve_function_scopes_and_grouping() {
    let source = format!("{}0;{}", "(function(){".repeat(40), "})()".repeat(40));
    for goal in [Goal::Script, Goal::Strict] {
        let p = program(&source, goal).unwrap();
        let mut statement = p.body[0];
        let mut scope = 0;
        for _ in 0..40 {
            let Kind::Expression(call) = p.node(statement).kind else { panic!() };
            let Kind::Call(callee, args) = &p.node(call).kind else { panic!() };
            assert!(args.is_empty() && p.node(*callee).is_parenthesized());
            let Kind::Function(f) = &p.node(*callee).kind else { panic!() };
            assert_eq!(p.scopes[f.scope].parent, Some(scope));
            assert_eq!(f.strict, goal == Goal::Strict);
            scope = f.scope;
            statement = f.body[0];
        }
        let Kind::Expression(leaf) = p.node(statement).kind else { panic!() };
        assert!(matches!(p.node(leaf).kind, Kind::Number(0.0)));
    }
    script(&format!("{}0;{}", "(()=>{".repeat(40), "})()".repeat(40)));
    reject(&source[..source.len() - 1], Goal::Script);
}

#[test]
fn grouping_resumes_the_correct_expression_tail() {
    let p = script("((a + b) * c, d)();");
    let Kind::Call(target, _) = p.node(expression(&p, 0)).kind else { panic!() };
    let Kind::Binary(Op::Comma, mul, _) = p.node(target).kind else { panic!() };
    let Kind::Binary(Op::Mul, add, _) = p.node(mul).kind else { panic!() };
    assert!(p.node(target).is_parenthesized());
    assert!(p.node(add).is_parenthesized());
    assert!(matches!(p.node(add).kind, Kind::Binary(Op::Add, ..)));
    script("((x) => x)(1); ((...xs) => xs)(1); ((async (x) => x))(); ((a?.b).c)();");
    script("new ((f()))(); for (((x in y)); false; ); ((a ?? b) || c);");
    for src in ["((x)) => x", "((x), y) => x", "((...xs))", "((a),)", "((async)(x) => x)"] {
        reject(src, Goal::Script);
    }
}

#[test]
fn iterative_groups_honor_depth_and_callback_limits() {
    let grouped = |count| units(&format!("{}x{}", "(".repeat(count), ")".repeat(count)));
    for limit in [1, 5, 48, usize::MAX] {
        let max = limit.min(48);
        parse(&grouped(max), Goal::Script, limit, |_, _| Ok(()), || Ok(())).unwrap();
        let err = parse(&grouped(max + 1), Goal::Script, limit, |_, _| Ok(()), || Ok(())).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Limit);
    }
    let source = units(&format!("{}0;{}", "(function(){".repeat(60), "})()".repeat(60)));
    let err = parse(&source, Goal::Script, 10, |_, _| Ok(()), || Ok(())).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Limit);
    let mut polls = 0;
    let err = parse(&source, Goal::Script, 48, |_, _| Ok(()), || {
        polls += 1;
        if polls == 2 { Err(ErrorKind::Stopped) } else { Ok(()) }
    }).unwrap_err();
    assert_eq!((err.kind, err.offset), (ErrorKind::Stopped, 256));
}

#[test]
fn no_in_reaches_concise_arrow_bodies_in_loop_initializers() {
    for head in [
        "x => x in obj", "(x) => x in obj", "async x => x in obj",
        "async (x) => x in obj", "const f = () => x in obj",
        "let f = x => y => y in obj", "f = x => ok ? x : y in obj",
        "f = ok ? a : x => x in obj", "first(), x => x in obj",
    ] {
        let src = format!("for ({head}; false; ) break;");
        reject(&src, Goal::Script);
        reject(&src, Goal::Strict);
    }
    reject("function* g(){ for (yield x => x in obj;;); }", Goal::Script);
    reject("function* g(){ for (yield* x in obj;;); }", Goal::Script);
    reject("function* g(){ for (var x = yield* in obj); }", Goal::Script);
}

#[test]
fn no_in_stops_at_nested_expression_and_statement_boundaries() {
    for head in [
        "(x => x in obj)", "((x) => x in obj)", "((async x => x in obj))",
        "(async (x) => x in obj)", "x => (x in obj)", "(x = key in obj) => x",
        "x => { return x in obj; }", "x => ok ? x in obj : false",
        "ok ? x => x in obj : fallback", "f(x => x in obj)", "x => [x in obj]",
        "let f = x => (y => y in obj)", "x => ({ has: x in obj })",
    ] {
        let src = format!("for ({head}; false; ) break;");
        program(&src, Goal::Script).unwrap();
        program(&src, Goal::Strict).unwrap();
    }
    script("for (; x => x in obj; () => key in obj);");
    script("function* g(){ for (yield (x => x in obj);;); }");
    script("function* g(){ for (var x = yield in obj); }");
    let p = script("for (var f = x => x in obj);");
    let Kind::ForIn { init, value, .. } = p.node(p.body[0]).kind else { panic!() };
    let Kind::Declaration(Binding::Var, bindings) = &p.node(init).kind else { panic!() };
    assert!(matches!(p.node(bindings[0].1.unwrap()).kind, Kind::Function(_)));
    assert!(matches!(&p.node(value).kind, Kind::Identifier(name) if name == "obj"));
}
