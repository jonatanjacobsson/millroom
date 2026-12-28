//! The words and phrases of `scripts/intake.py`, in the order the reader tries them.

pub const DEMO_TOOL_NAME: &str = "Demo 6 mm flat end mill";

/// Named parts of patterns, written `«NAME»` where they are used.
pub const PARTS: &[(&str, &str)] = &[
    ("N", r"\d+(?:\.\d+)?"),
    ("UNIT", r"(?:\s*(?:mm|millimet(?:er|re)s?|millimeter|cm|centimet(?:er|re)s?)(?![a-zåäö/]))"),
    ("L", r"(«N»)(«UNIT»)?"),
    ("TIMES", r"\s*(?:x|\*|\bby\b)\s*"),
    ("DIMS", r"«L»«TIMES»«L»(?:«TIMES»«L»)?"),
    ("MATERIALS", r"synthetic stock|aluminium|aluminum|plywood|plyfa|mdf|acrylic|akryl|birch|björk|oak|ek|maple|lönn|pine|furu|beech|bok|walnut|valnöt|steel|stål|brass|mässing|copper|koppar|hdpe|pom|delrin|nylon|polycarbonate"),
    ("MATERIAL", r"\b(«MATERIALS»)\b"),
    ("STOCK", r"(?:stock|plate|block|blank|board|sheet|slab|platta(?:n)?|skiva(?:n)?|ämne(?:t)?|klots(?:en)?)\b"),
    ("HOLE", r"\b(?:holes?|bores?|borehole|[a-zåäö]*hål(?:et|en)?)\b"),
    ("POCKET", r"\b(?:pockets?|ficka(?:n)?|fickor(?:na)?|urfräsning(?:en)?|urtag(?:et)?|recess|cavity)\b"),
    ("ROUND", r"\b(?:round|circular|circle|rund[at]?|cirkulär[at]?|cirkel)\b"),
    ("GROOVE", r"\b(?:groove|centerline|centreline|rectangle|rektangel(?:n)?)\b"),
    ("PART", r"\b(?:brackets?|spacers?|gussets?|cleats?|shims?|distans(?:er|en|erna)?|parts?|pieces?|panels?|shelf|shelves|tiles?|rectangles|fästen?|fästet|konsol(?:er|en)?(?:na)?|detalj(?:er|en)?|delar(?:na)?|rektanglar)\b"),
    ("PLATES", r"\b(?:plates|blocks|blanks|boards|sheets|slabs|plattor(?:na)?|skivor(?:na)?)\b"),
    ("FEATURE", r"«HOLE»|«POCKET»|«GROOVE»|«PART»"),
    ("NOT", r"\b(?:no|not|without|skip|remove|drop|delete|forget|ignore|never ?mind|cancel|utan|inga|ingen|inte|ta bort|skippa|strunta i|släng)\b"),
    ("OWNER", r"(?:part|bracket|piece|panel|detalj(?:en)?|del(?:en)?|fäste(?:t)?|konsol(?:en)?)"),
    // Up to three words between a preposition and the stock sizes, none of them a feature.
    ("WORDS", r"(?:(?!(?:with|med|and|och)\b)(?!(?:«FEATURE»))[a-zåäö-]+\s+){0,3}?"),
    ("SPOIL", r"(?:spoil[\s-]?board|waste[\s-]?board|offerskivan|offerbrädan|spillskivan|underlaget|bed)"),
    ("KNOWN", r"«HOLE»|«POCKET»|«ROUND»|«GROOVE»|«PART»|«STOCK»|«MATERIAL»|\b(?:cutter|end ?mill|endmill|bit|tool|[a-zåäö]*fräs\w*|clamps?|fixtures?|spoil ?board|offerskiv\w*|material|stock|tool ?box|verktyg\w*|example|exempel|draft|utkast|preview|program|job|jobb|detalj\w*|cut ?out|setup|brief|file|fil)\b"),
];

/// What the reader recognizes but cannot draft: label and pattern.
pub const UNSUPPORTED: &[(&str, &str)] = &[
    (
        "chamfer or bevel",
        r"\b(?:chamfer\w*|bevel\w*|(?:av)?fas(?:ning|ad|en|a)\w*|fas)\b",
    ),
    (
        "edge fillet or rounded outside corners",
        r"\b(?:fillet\w*|round[- ]?over|(?:rounded|radiused) (?:outside |outer )?(?:edges?|corners?)|(?:av)?rundade? (?:kanter?|hörn)|(?:av)?rund(?:a|at|ning\w*) (?:på )?(?:kant\w*|hörn\w*)|radie (?:på )?(?:kant\w*|hörn\w*)|(?:radius|round) (?:on |off )?(?:the )?(?:outside |outer )?(?:edges|corners))\b",
    ),
    (
        "sharp inside corners (the cutter leaves its radius)",
        r"\b(?:sharp|square|crisp|90[- ]degree)\s+(?:inside\s+|internal\s+|inner\s+)?corners?\b|\bskarpa\s+(?:inner)?hörn\b",
    ),
    (
        "countersink",
        r"\b(?:countersink\w*|countersunk|(?:för|ned)sänk\w*)\b",
    ),
    (
        "counterbore",
        r"\b(?:counter[- ]?bore\w*|c-?bore)\b",
    ),
    (
        "thread or tapping",
        r"\b(?:thread\w*|tapped|tapping|tap|gäng\w*|m\d{1,2})\b",
    ),
    (
        "engraving or lettering",
        r"\b(?:engrav\w*|etch(?:ed|ing)?|graver\w*|gravyr\w*|(?:in)?rista\w*|lettering|letters|text|logo\w*|my name|mitt namn|numbering|serial numbers?|märkning\w*|numrering)\b",
    ),
    (
        "slot (only a closed centerline rectangle is drafted)",
        r"\b(?:slot(?:s|ted)?|spår(?:et|en)?|skåra\w*)\b",
    ),
    (
        "tolerance or fit without a number (state ± mm, or drop it)",
        r"\b(?:toleran\w*|passform\w*|(?:press|glid)?passning\w*|(?:press|slip|snug|tight|loose|interference|friction|sliding)[- ]?fit\w*|snug(?:ly)?|snäv\w*|tight|h[67])\b",
    ),
    (
        "fit to another object (give the finished size)",
        r"\b(?:(?:to|must|should|needs? to|has to) fit|(?:that|which) fits)\s+(?:a|an|my|the)\s+(?!(?:sheet|stock|board|plate|blank)\b)\w+|\b(?:ska passa|som passar)\b",
    ),
    (
        "surface finish or post-processing",
        r"\b(?:smooth (?:finish|surface|bottom|floor)|surface finish|sand(?:ed|ing)|deburr\w*|polish\w*|anodi[sz]\w*|paint(?:ed|ing)?|slät\w* (?:yt|bott)\w*|ytfinish|slipa[td]?|polera\w*|avgrada\w*|måla[td]?)\b",
    ),
    (
        "spacing or pattern (give each position)",
        r"\b(?:(?:evenly|equally)[- ]spaced|spaced (?:evenly|equally)|bolt circle|pattern|grid|array|staggered|jämnt (?:fördelad\w*|utspridd\w*)|hålbild\w*|mönster|rutnät)\b",
    ),
    (
        "mirrored or symmetric layout",
        r"\b(?:mirror\w*|symmetric\w*|spegel\w*|symmetrisk\w*)\b",
    ),
    (
        "facing or surfacing",
        r"\b(?:facing|surfacing|flatten\w*|face (?:the )?(?:stock|top|surface)|planing|planfräsning\w*|planfräsa)\b",
    ),
    (
        "keyhole",
        r"\b(?:key ?holes?|nyckelhål\w*)\b",
    ),
    (
        "non-rectangular outline",
        r"\b(?:hexagon\w*|triang\w+|octagon\w*|ellipse|elliptical|oval\w*|star|gear|kugg\w*|l-shaped?|l-bracket|trapezoid\w*|curved|arch(?:ed)?|freeform|irregular|sexkant\w*|disc|disk|rondell|ring|washer|bricka|coaster\w*|underlägg\w*|(?:round|circular)\s+(?:part|plate|board|top|table ?top|sign|blank|cut[\s-]?outs?)|(?:circle|circular|round)\s+cut[\s-]?outs?|rund(?:a)?\s+(?:skiva|platta|bricka))\b",
    ),
    (
        "angled or tapered surface",
        r"\b(?:angle[ds]?|angled|slanted|sloped|tapered|taper|vinklad\w*|lutande)\b|\d\s*(?:°|deg\b|degrees|grader)",
    ),
    (
        "3D surface or V-carve",
        r"\b(?:3-?d|dome|sphere|relief|v-?carv\w*)\b",
    ),
    (
        "island, boss, ledge or edge step",
        r"\b(?:island|boss|raised|lip|ledge|rabbet|rebate|dado|keyway|t-slot|dovetail|fals(?:ning)?)\b",
    ),
    (
        "second side or undercut",
        r"\b(?:both sides|two[- ]sided|double[- ]sided|flip\w*|back ?side|undercut\w*|baksidan?|dubbelsidig\w*)\b",
    ),
    (
        "box, lid or hardware assembly (describe the flat parts)",
        r"(?<!fixture )(?<!tool )\b(?:box|boxes|lid|låda|lådan|lada|hinge\w*|gångjärn|magnets?|knob|finger joints?|fingertapp\w*)\b",
    ),
    (
        "shape with no defined geometry (describe it as a pocket, hole or groove with sizes)",
        r"(?<!tool )\b(?:channel\w*|window|notch\w*|holder|stand|peg|tenon|mortise|tongue|clip|hook|opening|ränna|fönster|hållare)\b",
    ),
    (
        "finishing pass or milling direction",
        r"\b(?:finish(?:ing)? (?:pass|cut)|climb[- ]?mill\w*|climb cut\w*|conventional[- ]?mill\w*|spring pass|roughing|finskär)\b",
    ),
    (
        "handle outside the toolbox example",
        r"\b(?:handle|handles|handtag\w*)\b",
    ),
    (
        "ramped or helical entry",
        r"\b(?:ramp(?:ed|ing)?|helix|helical)\b",
    ),
    (
        "cutter other than a straight flat end mill",
        r"\b(?:ball[- ]?nose|ballnose|kulfräs\w*|v-?bit|v bit|vee bit|drill bit|chamfer mill|tapered (?:bit|cutter))\b",
    ),
    (
        "inch dimensions (state millimetres)",
        r#"\b(?:inch(?:es)?|tum|thou)\b|\d\s*\""#,
    ),
    (
        "inset measured to the hole edge (give inset to the hole center)",
        r"\b(?:edge[- ]to[- ]edge|to the (?:edge of the hole|hole edge)|kant till kant)\b",
    ),
    (
        "cut-out without holding tabs",
        r"\b(?:no|without|utan|inga)\s+(?:holding\s+)?(?:tabs|bryggor)\b",
    ),
];

pub const FILLER: &[&str] = &[
    "a", "an", "the", "it", "its", "is", "be", "make", "made", "it's", "size", "sized", "change", "to", "of",
    "please", "now", "actually", "instead", "should", "rather", "not", "but", "mm", "cm", "big", "large", "one",
    "den", "det", "ett", "en", "gör", "ändra", "till", "istället", "nu", "snälla", "vara", "ska", "bli", "mot",
    "så", "then", "just", "only", "also", "too",
];

pub const CHANGE_WORDS: &str = r"\b(?:make|change|instead|actually|update|correct|ändra|istället|gör\s+(?:den|det)|byt)\b";
pub const APPEND_WORDS: &str = r"\b(?:another|also|add|one more|a second|additional|en till|ett till|ytterligare|lägg till|dessutom)\b";
pub const RESET_WORDS: &str = r"\b(?:start over|new part|new job|ny detalj|nytt jobb|börja om)\b";
pub const LONE_THING: &str = r"^\s*(?:a|an|en|ett|some|my|min|mitt|några)\s+([a-zåäö-]+(?:\s+[a-zåäö-]+){0,2})\s*$";

/// Requests a supplied job cannot silently leave out.
pub const MACHINING_REQUESTS: &[&str] = &[
    "chamfer", "edge fillet", "sharp inside", "countersink", "counterbore", "thread", "engraving", "slot",
    "angled", "3D surface", "second side", "ramped", "cutter other", "finishing pass", "facing", "keyhole",
];
