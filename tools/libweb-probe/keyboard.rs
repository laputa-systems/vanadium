
// Adapted from Ladybird's html/key_input.rs.
// Copyright (c) 2026-present, the Ladybird developers.
// SPDX-License-Identifier: BSD-2-Clause
// See LICENSE.ladybird.

/// cbindgen:ignore
mod host_keyboard {
    use super::*;

    const _: () = {
        assert!(KeyCode::Key_A as u32 == 65 && KeyCode::Key_Z as u32 == 90);
        assert!(KeyCode::Key_0 as u32 == 48 && KeyCode::Key_9 as u32 == 57);
        assert!(KeyCode::Key_Space as u32 == 32 && KeyCode::Key_Return as u32 == 13);
    };

    /// # Safety
    /// On the page thread lend the active document and, for an insertion, a
    /// non-null, aligned span of readable UTF-16 units. No borrow may overlap
    /// the event dispatch or the synchronous callbacks that it can run.
    // SAFETY: The static overlay owns the symbol declared by probe.cpp.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn lb_handle_keyboard(
        document: EntryNode<'_>,
        phase: u8,
        key: u8,
        units: *const u16,
        len: usize,
    ) -> i32 {
        let _user_key_press = UserKeyPressOrPaste::new();
        let (mut main_thread, document) = document.enter();
        let Some(handler) = hooks::event_handler_of_document(&mut main_thread, document).non_null() else {
            return 2;
        };
        let mut input = KeyInput::new(&mut main_thread, handler);
        let result = if phase == 0 {
            if key != 0 || units.is_null() || len > 4096 {
                return 1;
            }
            // SAFETY: The facade lends the aligned, initialized units for this call.
            let text = ak::Utf16String::from_utf16(unsafe { core::slice::from_raw_parts(units, len) });
            if !input.state.is_active_and_fully_active(document) {
                return 2;
            }
            if input.state.input_events_target(input.main_thread).is_none() {
                return 2;
            }
            let data = InputData::string(&text);
            let mut result = input.fire_beforeinput_event(handler, InputType::InsertText, data, None);
            if result == EventResult::Accepted && input.state.is_active_and_fully_active(document) {
                result = input.fire_text_input_event(handler, data);
            }
            if result == EventResult::Accepted && input.state.is_active_and_fully_active(document)
                && let Some(target) = input.state.input_events_target(input.main_thread)
            {
                target.edit(input.main_thread, InputEventsTargetEdit::Insert, InputType::InsertText, data, 0);
            }
            result
        } else {
            if len != 0 || !matches!(key, b'a'..=b'z' | b'0'..=b'9' | b' ' | b'\r') {
                return 1;
            }
            let code = u32::from(key.to_ascii_uppercase());
            let stroke = KeyStroke {
                key: code, modifiers: 0, code_point: u32::from(key), physical_key: code,
                unmodified_key: code, repeat: false, should_insert_text: true,
                async_scroll_performed_default_action: false, native_editing_binding_resolved: false,
            };
            match phase {
                1 => {
                    let event = input.key_event(KeyEventName::Keydown, &stroke, None);
                    input.fire_keyboard_event(handler, &event)
                }
                3 => {
                    let focus = input.state.focused_area();
                    let event = input.key_event(KeyEventName::Keypress, &stroke, None);
                    let result = input.fire_keyboard_event(handler, &event);
                    if result == EventResult::Accepted && input.state.is_active_and_fully_active(document)
                        && input.state.focused_area() == focus
                        && let Some(target) = input.state.input_events_target(input.main_thread)
                    {
                        input.handle_key_for_input_events_target(target, document, &stroke, &mut 0)
                    } else {
                        result
                    }
                }
                _ => return 1,
            }
        };
        if result == EventResult::Dropped { 2 } else { 0 }
    }
}
