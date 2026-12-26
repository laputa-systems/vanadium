use super::{Error, Feature, Limit, Match, Regex, SyntaxError};

fn compile(pattern: &[u8], flags: &[u8]) -> Regex {
    Regex::compile(pattern, flags, 128, || Ok::<_, ()>(())).unwrap()
}

fn search(pattern: &[u8], input: &[u8]) -> Option<Match> {
    compile(pattern, b"").exec(input, 0, || Ok::<_, ()>(())).unwrap()
}

#[test]
fn alternatives_backtrack_with_capture_rollback() {
    let m = search(b"(a(b)|a)b", b"xab").unwrap();
    assert_eq!(m.capture(0), Some(1..3));
    assert_eq!(m.capture(1), Some(1..2));
    assert_eq!(m.capture(2), None);
    assert_eq!(m.capture(usize::MAX), None);
    assert_eq!(search(b"a|ab", b"ab").unwrap().capture(0), Some(0..1));
    assert_eq!(search(b"|x", b"x").unwrap().capture(0), Some(0..0));
    assert_eq!(search(b"ab|c", b"ac").unwrap().capture(0), Some(1..2));
}

#[test]
fn repeat_order_and_register_lifetime() {
    let m = search(b"^(a{1,3}?)(a+)(a?)$", b"aaaa").unwrap();
    assert_eq!(m.capture(1), Some(0..1));
    assert_eq!(m.capture(2), Some(1..4));
    assert_eq!(m.capture(3), Some(4..4));
    let m = search(b"(?:x(.)?z){2}", b"xyzxz").unwrap();
    assert_eq!(m.capture(1), None);
    let m = search(b"((a)?b)+b$", b"abb").unwrap();
    assert_eq!(m.capture(1), Some(0..2));
    assert_eq!(m.capture(2), Some(0..1));
    assert!(search(b"(ab){2,}", b"ab").is_none());
    assert_eq!(search(b"a{0}b", b"ab").unwrap().capture(0), Some(1..2));
    assert_eq!(search(b"a{foo}", b"a{foo}").unwrap().capture(0), Some(0..6));
}

#[test]
fn nullable_repeats_reject_only_optional_empty_iterations() {
    assert_eq!(search(b"(a?)*", b"").unwrap().capture(1), None);
    assert_eq!(search(b"(a?)+", b"").unwrap().capture(1), Some(0..0));
    assert_eq!(search(b"((?:|b)*)", b"bbb").unwrap().capture(1), Some(0..3));
    assert_eq!(search(b"((?:)*)*", b"").unwrap().capture(1), None);
    assert!(search(b"(a?)*b", b"aaa").is_none());
}

#[test]
fn lookahead_commits_its_first_success() {
    let m = search(br"(?=(a+))a*b\1", b"baabac").unwrap();
    assert_eq!(m.capture(0), Some(2..5));
    assert_eq!(m.capture(1), Some(2..3));
    assert!(search(b"^(?!ab|cd)..", b"cd").is_none());
    let m = search(br"^(?!(a)b)a\1$", b"a").unwrap();
    assert_eq!(m.capture(1), None);
    assert!(search(br"^(?=(?=x)x)x$", b"x").is_some());
}

#[test]
fn references_to_absent_and_open_groups_are_empty() {
    assert!(search(br"^\1(a\1)$", b"a").is_some());
    assert!(search(br"^(a|(b))\2c$", b"ac").is_some());
    assert!(search(br"^(ab)\1$", b"abac").is_none());
    assert!(compile(br"^(ab)\1$", b"i").exec(b"abAB", 0, || Ok::<_, ()>(())).unwrap().is_some());
}

#[test]
fn classes_boundaries_and_escapes() {
    assert!(search(br"^\b[a-z-]+\d\w\b\s\D\S\W$", b"a-b5_ xY.").is_some());
    assert!(search(br"^[^\da-z][\D][\b]\t\n\r\v\f\0\cA\x2f\u0041$", b"-!\x08\t\n\r\x0b\x0c\0\x01/A").is_some());
    assert!(search(br"[\d-a]", b"-").is_some());
    assert!(search(br"a\Bb", b"ab").is_some());
    assert!(search(b"[]", b"x").is_none());
    assert!(search(b"[^]", b"\n").is_some());
    let re = compile(br"^\s\S$", b"u");
    assert!(re.exec(&[0xfeffu16, 0x85], 0, || Ok::<_, ()>(())).unwrap().is_some());
}

#[test]
fn flags_and_mixed_widths() {
    let re = compile(b"^([a-z]+).$", b"dgimsy");
    assert_eq!(re.capture_count(), 1);
    let input = [10u16, 65, 98, 0x2028];
    assert!(re.exec(&input, 0, || Ok::<_, ()>(())).unwrap().is_none());
    let m = re.exec(&input, 1, || Ok::<_, ()>(())).unwrap().unwrap();
    assert_eq!(m.capture(1), Some(1..3));
    assert_eq!(m.capture(0), Some(1..4));
    let re = Regex::compile(&[0xc9u16], &[105u16], 0, || Ok::<_, ()>(())).unwrap();
    assert!(re.exec(b"\xe9", 0, || Ok::<_, ()>(())).unwrap().is_some());
    assert!(compile(b"s", b"i").exec(&[0x17fu16], 0, || Ok::<_, ()>(())).unwrap().is_none());
    assert!(search(b"^.$", b"\r").is_none());
    assert!(search(b"a$", b"a\n").is_none());
    assert!(compile(b"", b"").exec(b"", usize::MAX, || Ok::<_, ()>(())).unwrap().is_none());
}

#[test]
fn unicode_pairs_indices_and_lone_surrogates() {
    let input = [0xd83du16, 0xde00, 0xd83d];
    for pattern in [br"\uD83D\uDE00".as_slice(), br"[\u{1F600}-\u{1F601}]", b"."] {
        let re = compile(pattern, b"uy");
        let m = re.exec(&input, 1, || Ok::<_, ()>(())).unwrap().unwrap();
        assert_eq!(m.capture(0), Some(0..2));
    }
    let re = Regex::compile(&input[..1], b"u", 0, || Ok::<_, ()>(())).unwrap();
    assert_eq!(re.exec(&input, 0, || Ok::<_, ()>(())).unwrap().unwrap().capture(0), Some(2..3));
    let re = compile(b".", b"");
    assert_eq!(re.exec(&input, 0, || Ok::<_, ()>(())).unwrap().unwrap().capture(0), Some(0..1));
}

#[test]
fn backreferences_respect_unicode_boundaries_and_backtrack() {
    let poll = || Ok::<_, ()>(());
    let lead = 0xd83du16;
    let trail = 0xde00u16;
    let split = [lead, lead, trail];
    for pattern in [br"^(.)\1".as_slice(), br"^(?<unit>.)\k<unit>"] {
        let unicode = compile(pattern, b"u");
        assert_eq!(unicode.exec(&split, 0, poll).unwrap(), None);
        for input in [[lead, lead, lead], [trail, trail, trail], [65, 65, trail]] {
            let found = unicode.exec(&input, 0, poll).unwrap().unwrap();
            assert_eq!(found.capture(0), Some(0..2));
        }
        let pair = unicode.exec(&[lead, trail, lead, trail], 0, poll).unwrap().unwrap();
        assert_eq!(pair.capture(0), Some(0..4));
        assert_eq!(pair.capture(1), Some(0..2));
        let legacy = compile(pattern, b"").exec(&split, 0, poll).unwrap().unwrap();
        assert_eq!(legacy.capture(0), Some(0..2));
    }
    let fallback = compile(br"^(.)(?:\1|.)", b"u").exec(&split, 0, poll).unwrap().unwrap();
    assert_eq!(fallback.capture(0), Some(0..3));
}

#[test]
fn invalid_patterns_are_distinct_from_missing_features() {
    for pattern in [b"(".as_slice(), b")", b"[x", b"[b-a]", b"a{5,2}", b"*", b"\\", b"a**", b"(?z)"] {
        assert!(matches!(Regex::compile(pattern, b"", 10, || Ok::<_, ()>(())), Err(Error::Syntax { .. })));
    }
    for pattern in [br"\u{110000}".as_slice(), br"\1", br"\x", br"\a", br"[\d-a]", b"(?=x)+", b"a{"] {
        assert!(matches!(Regex::compile(pattern, b"u", 10, || Ok::<_, ()>(())), Err(Error::Syntax { .. })));
    }
    for flags in [b"uv".as_slice(), b"ii", b"z", b"\xff"] {
        assert!(matches!(Regex::compile(b"", flags, 0, || Ok::<_, ()>(())), Err(Error::Syntax { .. })));
    }
    for (pattern, flags, feature) in [
        (b"(?<=x)".as_slice(), b"u".as_slice(), Feature::Lookbehind),
        (br"\p{L}", b"u", Feature::UnicodePropertyEscape),
        (b"(?i:x)", b"u", Feature::Modifiers),
        (br"(?<\u{10400}>x)", b"", Feature::UnicodeCaptureIdentifier),
        (b"[a-\xff]", b"i", Feature::NonAsciiCaseInsensitiveRange),
        (b"", b"v", Feature::UnicodeSets),
        (b"", b"ui", Feature::UnicodeCaseFolding),
    ] {
        let error = Regex::compile(pattern, flags, 10, || Ok::<_, ()>(())).unwrap_err();
        assert_eq!(error, Error::Unsupported(feature));
    }
}

#[test]
fn diagnostics_preserve_offsets_and_display_text() {
    let poll = || Ok::<_, std::convert::Infallible>(());
    let flags = Regex::compile(b"pattern", b"gii", 1, poll).unwrap_err();
    assert_eq!(flags, Error::Syntax { offset: 2, reason: SyntaxError::InvalidFlags });
    assert_eq!(flags.to_string(), "Invalid regular expression flags at offset 2");
    let pattern = Regex::compile(&[0xd83du16, 0xde00, 40], b"u", 1, poll).unwrap_err();
    assert_eq!(pattern, Error::Syntax { offset: 3, reason: SyntaxError::UnterminatedGroup });
    assert_eq!(pattern.to_string(), "Unterminated group at offset 3");
    let feature = Regex::compile(b"(?<=x)", b"", 1, poll).unwrap_err();
    assert_eq!(feature.to_string(), "unsupported RegExp lookbehind");
    let limit = Regex::compile(b"()", b"", 0, poll).unwrap_err();
    assert_eq!(limit.to_string(), "RegExp nesting depth exceeded");
}

#[test]
fn limits_and_interruptions_are_never_reported_as_no_match() {
    let poll = || Ok::<_, ()>(());
    assert_eq!(Regex::compile(b"((a))", b"", 1, poll).unwrap_err(), Error::Limit(Limit::NestingDepth));
    assert_eq!(Regex::compile(&vec![b'x'; 65_537], b"", 1, poll).unwrap_err(), Error::Limit(Limit::PatternLength));
    let mut polls = 0;
    let stopped = Regex::compile(b"[abc]", b"", 1, || {
        polls += 1;
        if polls == 5 { Err(7) } else { Ok(()) }
    });
    assert!(matches!(stopped, Err(Error::Stop(7))));
    let re = compile(b"^(a+)+b", b"");
    let mut polls = 0;
    let stopped = re.exec(&[b'a'; 100], 0, || {
        polls += 1;
        if polls == 10 { Err(9) } else { Ok(()) }
    });
    assert_eq!(stopped, Err(Error::Stop(9)));
    let re = compile(b"(?:){99999999999999999999999999}", b"");
    assert_eq!(re.exec(b"", 0, poll), Err(Error::Limit(Limit::SavedRegisters)));
    let re = compile(b"(?:a|a)*", b"");
    assert_eq!(re.exec(&vec![b'a'; 65_536], 0, poll), Err(Error::Limit(Limit::BacktrackStack)));
}

#[test]
fn adversarial_search_is_bounded_without_an_embedder_stop() {
    let re = compile(b"^(a+)+b", b"");
    assert_eq!(re.exec(&[b'a'; 40], 0, || Ok::<_, ()>(())), Err(Error::Limit(Limit::ExecutionSteps)));
    assert_eq!(re.exec(b"aab", 0, || Ok::<_, ()>(())).unwrap().unwrap().capture(1), Some(0..2));
}

#[test]
fn nested_groups_do_not_recurse_on_the_native_stack() {
    let mut pattern = vec![b'('; 4096];
    pattern.push(b'a');
    pattern.extend([b')'; 4096]);
    let re = Regex::compile(&pattern, b"", 4096, || Ok::<_, ()>(())).unwrap();
    let found = re.exec(b"za", 0, || Ok::<_, ()>(())).unwrap().unwrap();
    assert_eq!(found.capture(1), Some(1..2));
    assert_eq!(found.capture(4096), Some(1..2));
}

#[test]
fn capture_names_are_decoded_and_reported_in_source_order() {
    let pattern = r"^\k<a>(?<z>é)(?<\u{61}>.)(?<$_2\u200c>x)\k<z>\k<a>\k<$_2\u200c>$";
    let pattern: Vec<_> = pattern.encode_utf16().collect();
    let poll = || Ok::<_, ()>(());
    let re = Regex::compile(&pattern, b"", 10, poll).unwrap();
    let metadata: Vec<_> = re.named_captures().collect();
    assert_eq!(metadata, [("z", &[1][..]), ("a", &[2]), ("$_2\u{200c}", &[3])]);
    assert_eq!(re.capture_count(), 3);
    let m = re.exec(b"\xe9bx\xe9bx", 0, poll).unwrap().unwrap();
    assert_eq!(m.capture(2), Some(1..2));
    assert_eq!(re.exec(b"\xe9bx\xe9cx", 0, poll).unwrap(), None);
    assert!(search(br"^(?<\u00e9>a\k<\u00E9>)\1$", b"aa").is_some());
    assert!(search(br"^\k<unknown>$", b"k<unknown>").is_some());
    assert!(search(br"^[\k]$", b"k").is_some());
}

#[test]
fn duplicate_names_need_disjoint_alternatives() {
    let re = compile(br"^(?:(?<x>a)|(?:(?<x>b)|(?<x>c)))+\k<x>$", b"u");
    assert_eq!(re.named_captures().next(), Some(("x", &[1, 2, 3][..])));
    let poll = || Ok::<_, ()>(());
    let m = re.exec(b"abcc", 0, poll).unwrap().unwrap();
    assert_eq!(m.capture(1), None);
    assert_eq!(m.capture(2), None);
    assert_eq!(m.capture(3), Some(2..3));
    assert_eq!(re.exec(b"abca", 0, poll).unwrap(), None);
    assert!(search(br"^(?:(?<x>a)|b)\k<x>$", b"b").is_some());
    for pattern in [
        br"(?<x>a)(?<x>b)".as_slice(), br"(?<x>a|(?<x>x))", br"(?<x>a)(?:b|(?<x>c))",
        br"(?:(?<x>a)|b)(?<x>c)", br"(?<x>a)(?<\u0078>x)", br"(?:(?<x>x)|(?<x>y))(?<x>z)",
    ] {
        let error = Regex::compile(pattern, b"", 10, poll).unwrap_err();
        assert!(matches!(error, Error::Syntax { reason: SyntaxError::DuplicateCaptureGroupName, .. }));
    }
}

#[test]
fn named_references_follow_each_iteration_of_mixed_alternatives() {
    let re = compile(br"(?:(?:(?<key>a)|(?<key>b)|(c)|(?<other>d)|(?<key>e))\k<key>){3}", b"");
    let names: Vec<_> = re.named_captures().collect();
    assert_eq!(names, [("key", &[1, 2, 5][..]), ("other", &[4][..])]);
    let poll = || Ok::<_, ()>(());
    let m = re.exec(b"aeebbaab", 0, poll).unwrap().unwrap();
    assert_eq!(m.capture(0), Some(1..7));
    assert_eq!(m.capture(1), Some(5..6));
    for index in 2..=5 {
        assert_eq!(m.capture(index), None);
    }
    let m = re.exec(b"eecd", 0, poll).unwrap().unwrap();
    assert_eq!(m.capture(0), Some(0..4));
    assert_eq!(m.capture(4), Some(3..4));
    assert!(names[0].1.iter().all(|&i| m.capture(i).is_none()));
    assert_eq!(search(br"(?<k>b)|(?<k>a)", b"zzaab").unwrap().capture(2), Some(2..3));
}

#[test]
fn malformed_names_and_references_are_syntax_errors() {
    for (pattern, flags, expected) in [
        (br"(?<>x)".as_slice(), b"".as_slice(), SyntaxError::InvalidCaptureGroupName),
        (br"(?<0>x)", b"", SyntaxError::InvalidCaptureGroupName),
        (br"(?<x->x)", b"u", SyntaxError::InvalidCaptureGroupName),
        (br"(?<\uD800>x)", b"", SyntaxError::InvalidCaptureGroupName),
        (br"(?<\u{zz}>x)", b"", SyntaxError::InvalidUnicodeEscape),
        (br"\k", b"u", SyntaxError::InvalidNamedReference),
        (br"\k(?<x>x)", b"", SyntaxError::InvalidNamedReference),
        (br"[\k](?<x>x)", b"", SyntaxError::InvalidEscape),
        (br"\k<x>", b"u", SyntaxError::InvalidNamedCaptureReference),
        (br"(?<x>a)\k<y>", b"", SyntaxError::InvalidNamedCaptureReference),
    ] {
        let error = Regex::compile(pattern, flags, 10, || Ok::<_, ()>(())).unwrap_err();
        assert!(matches!(error, Error::Syntax { reason, .. } if reason == expected));
    }
}

#[test]
fn decimal_escapes_prefer_complete_group_numbers_before_legacy_octal() {
    assert!(search(br"^\2(a)(?<b>b)\2$", b"abb").is_some());
    assert!(search(br"^(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)\10$", b"abcdefghijj").is_some());
    assert!(search(br"^(a)\10\18\8\9$", b"a\x08\x01889").is_some());
    assert!(search(br"^\377\400\777+\08$", b"\xff 0?77\x008").is_some());
    assert!(search(br"^\1[(]\((?:a)[\1-\7][\8][\9]$", b"\x01((a\x0589").is_some());
    assert!(search(br"^(x)[\1]\1$", b"x\x01x").is_some());
    for pattern in [br"\01".as_slice(), br"\8", br"(x)\10", br"[\1]", br"[\9]"] {
        assert!(matches!(Regex::compile(pattern, b"u", 10, || Ok::<_, ()>(())), Err(Error::Syntax { .. })));
    }
}
