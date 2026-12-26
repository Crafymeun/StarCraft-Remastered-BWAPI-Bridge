//! The event and sound items of the header, the bindings and the reference.

use std::fmt::Write;

use super::{c_comment, c_defines, c_struct, cs_doc, cs_enum, cs_struct, listed, md_constants, md_paragraphs, md_struct, py_constants, py_struct};
use crate::abi::AbiStruct;
use crate::signals::{BwrEvent, EVENT_KINDS, SOUND_FLAGS, SOUND_RULES};

pub(super) const FUNCTIONS: [crate::abi::Export; 6] = {
    use crate::signals::*;
    [
        bwr_events_subscribe::EXPORT,
        bwr_events_poll::EXPORT,
        bwr_sound_set::EXPORT,
        bwr_sound_play::EXPORT,
        bwr_sound_stop::EXPORT,
        bwr_sound_rule::EXPORT,
    ]
};

const GROUPS: [(&str, &str, &str); 3] =
    [("BWR_EVENT_", "EVENT_", "Event kinds"), ("BWR_SOUND_FLAG_", "SOUND_FLAG_", "Sound flags"), ("BWR_SOUND_RULE_", "SOUND_RULE_", "Sound rules")];

fn groups() -> [(Vec<String>, super::Listed); 3] {
    [listed(&EVENT_KINDS), listed(&SOUND_FLAGS), listed(&SOUND_RULES)]
}

pub(super) fn c(o: &mut String) {
    for ((intro, constants), (prefix, _, _)) in groups().into_iter().zip(GROUPS) {
        c_comment(o, "", &intro);
        c_defines(o, prefix, &constants);
        writeln!(o).unwrap();
    }
    c_struct(o, &BwrEvent::STRUCT);
}

pub(super) fn cs(o: &mut String) {
    let [(kinds_intro, kinds), (flags_intro, flags), (rules_intro, rules)] = groups();
    cs_doc(o, "", &kinds_intro);
    writeln!(o, "public enum BwrEventKind : uint\n{{").unwrap();
    cs_enum(o, &kinds);
    writeln!(o, "}}\n").unwrap();
    cs_doc(o, "", &flags_intro);
    writeln!(o, "[Flags]\npublic enum BwrSoundFlags : uint\n{{\n    /// <summary>No bit, or no value.</summary>\n    None = 0,").unwrap();
    cs_enum(o, &flags);
    writeln!(o, "}}\n").unwrap();
    cs_doc(o, "", &rules_intro);
    writeln!(o, "public enum BwrSoundRule : uint\n{{").unwrap();
    cs_enum(o, &rules);
    writeln!(o, "}}\n").unwrap();
    cs_struct(o, &BwrEvent::STRUCT);
}

pub(super) fn py(o: &mut String) {
    for ((_, constants), (_, prefix, _)) in groups().into_iter().zip(GROUPS) {
        py_constants(o, prefix, &constants);
    }
    py_struct(o, &BwrEvent::STRUCT);
}

pub(super) fn md(o: &mut String) {
    writeln!(o, "## Events and sounds\n").unwrap();
    md_struct(o, &BwrEvent::STRUCT);
    for ((intro, constants), (prefix, _, title)) in groups().into_iter().zip(GROUPS) {
        writeln!(o, "### {title}\n").unwrap();
        md_paragraphs(o, &intro);
        md_constants(o, prefix, &constants);
    }
}
