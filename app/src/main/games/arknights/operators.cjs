"use strict";

// The public roster excludes temporary recruits. Group their separate PC
// bundles by character, without adding empty folders to everyone's library.
// 008 and 279 are old prefab IDs: the actual skeletons are nblade and fang.
const extra = new Map([
  ["夜刀", ["char_008_owl"]], ["芬", ["char_279_knit3"]],
  ["预备干员-近战", ["char_504_rguard"]], ["预备干员-后勤", ["char_506_rmedic"]],
  ["预备干员-术师", ["char_505_rcast", "char_604_ccast"]],
  ["预备干员-狙击", ["char_507_rsnipe", "char_603_csnipe"]],
  ["预备干员-重装", ["char_514_rdfend", "char_602_cdfend"]],
  ["预备干员-先锋", ["char_600_cpione"]], ["预备干员-近卫", ["char_601_cguard"]],
  ["预备干员-医疗", ["char_605_cmedic"]], ["预备干员-辅助", ["char_606_csuppo"]],
  ["预备干员-特种", ["char_607_cspec"]],
  ["Sharp", ["char_508_aguard", "char_609_acguad"]],
  ["Pith", ["char_509_acast", "char_612_accast"]],
  ["Touch", ["char_510_amedic", "char_613_acmedc"]],
  ["Stormeye", ["char_511_asnipe", "char_611_acnipe"]],
  ["暮落", ["char_512_aprot"]], ["郁金香", ["char_513_apionr", "char_608_acpion"]],
  ["机械师", ["char_610_acfend"]], ["电弧", ["char_614_acsupo"]], ["Misery", ["char_615_acspec"]],
  // The other forms of an operator are bundles of their own. They belong to her.
  ["阿米娅", ["char_1001_amiya2", "char_1037_amiya3"]],
  // Playable operators missing from the bundled offline roster.
  ["莫菲丝", ["char_4152_morphs"]], ["镜匠", ["char_4169_caledo"]],
  ["行铃", ["char_4170_hdbell"]], ["奥尔佳", ["char_4245_alga"]], ["塔露拉", ["char_4247_oxi"]]
]);
const byId = new Map([...extra].flatMap(([name, ids]) => ids.map(id => [id, name])));

// `portraitOwner` gives the operator a story portrait shows, by its bundle, as the game's scripts have it.
function operatorOf(report, lookup, portraitOwner = () => null) {
  const ids = new Set();
  const pattern = /^(?:(?:chararts|skinpack|arts\/dynchars)\/)?(char_\d+_[a-z0-9]+)(?:_[^/]*)?(?:\.[a-f0-9]{6})?\.ab$/;
  // A story portrait belongs to the operator it shows. Most are named after the operator; the
  // others (avg_1013_spchen_1 is Ch'en the Holungday) only the scripts can tell.
  const portrait = /^(?:avg\/characters\/)?((?:avg(?:new)?|char)_(\d+_[a-z0-9]+)_\d+)(?:\.[a-f0-9]{6})?\.ab$/;
  const of = bundle => {
    const own = bundle.match(pattern)?.[1];
    if (own) return own;
    const shown = bundle.match(portrait);
    if (!shown) return null;
    const told = portraitOwner("avg/characters/" + shown[1] + ".ab");
    return told || (lookup("char_" + shown[2]) ? "char_" + shown[2] : null);
  };
  for (const file of report.bundles) {
    const id = of(file.relative.replaceAll("\\", "/").toLowerCase());
    if (!id) return null;
    ids.add(id);
  }
  for (const file of report.identities) {
    const id = file.bundle ? of(file.bundle.toLowerCase()) :
      file.target.toLowerCase().match(/^(?:(?:front|back|build|illust|dyn_illust)_)?(char_\d+_[a-z0-9]+)(?=[_.@#])/)?.[1];
    if (!id) return null;
    ids.add(id);
  }
  if (ids.size !== 1) return null;
  const [id] = ids;
  return lookup(id) || byId.get(id) || null;
}

module.exports = { extra, operatorOf };
