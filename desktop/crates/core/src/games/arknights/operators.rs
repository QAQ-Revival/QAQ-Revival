//! Operators and operator ids the bundled roster does not have.

/// The public roster excludes temporary recruits. Their PC bundles are grouped by character,
/// without adding empty folders to everyone's library. 008 and 279 are old prefab ids: the actual
/// skeletons are nblade and fang.
pub const EXTRA: &[(&str, &[&str])] = &[
    ("夜刀", &["char_008_owl"]),
    ("芬", &["char_279_knit3"]),
    ("预备干员-近战", &["char_504_rguard"]),
    ("预备干员-后勤", &["char_506_rmedic"]),
    ("预备干员-术师", &["char_505_rcast", "char_604_ccast"]),
    ("预备干员-狙击", &["char_507_rsnipe", "char_603_csnipe"]),
    ("预备干员-重装", &["char_514_rdfend", "char_602_cdfend"]),
    ("预备干员-先锋", &["char_600_cpione"]),
    ("预备干员-近卫", &["char_601_cguard"]),
    ("预备干员-医疗", &["char_605_cmedic"]),
    ("预备干员-辅助", &["char_606_csuppo"]),
    ("预备干员-特种", &["char_607_cspec"]),
    ("Sharp", &["char_508_aguard", "char_609_acguad"]),
    ("Pith", &["char_509_acast", "char_612_accast"]),
    ("Touch", &["char_510_amedic", "char_613_acmedc"]),
    ("Stormeye", &["char_511_asnipe", "char_611_acnipe"]),
    ("暮落", &["char_512_aprot"]),
    ("郁金香", &["char_513_apionr", "char_608_acpion"]),
    ("机械师", &["char_610_acfend"]),
    ("电弧", &["char_614_acsupo"]),
    ("Misery", &["char_615_acspec"]),
    // The other forms of an operator are bundles of their own. They belong to her.
    ("阿米娅", &["char_1001_amiya2", "char_1037_amiya3"]),
    // Playable operators missing from the bundled offline roster.
    ("莫菲丝", &["char_4152_morphs"]),
    ("镜匠", &["char_4169_caledo"]),
    ("行铃", &["char_4170_hdbell"]),
    ("奥尔佳", &["char_4245_alga"]),
    ("塔露拉", &["char_4247_oxi"]),
];

/// The extra ids of an operator by its display name.
pub fn extra(name: &str) -> Option<&'static [&'static str]> {
    EXTRA.iter().find(|entry| entry.0 == name).map(|entry| entry.1)
}
