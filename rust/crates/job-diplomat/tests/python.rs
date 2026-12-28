//! The output of `scripts/diplomat_*.py` (Python 3.12, numpy 2.5) as digests and printed lines.
use millroom_job_diplomat::{make, make_with_summary};
use millroom_py::sha256;

struct Expected {
    name: &'static str,
    /// In the order they are written.
    files: &'static [(&'static str, &'static str)],
    printed: &'static str,
}

const EXPECTED: [Expected; 4] = [
    Expected {
        name: "diplomat_job",
        files: &[
            ("1-fixtur.nc", "880c85514b26dc1513a48637e939a9a2344d957da76444991fbf01571f77d9b7"),
            ("2-framsida.nc", "28204e03d01a393f580fc9db680cb4f4b8e1074d8c293ad3ebf8438f85efd556"),
            ("3-baksida.nc", "1d495e8e02250f80a59ce74bf7b345e38980c044fc80f9d545adf21fcced76d7"),
            ("4-spar.nc", "5a5cd114da1a53f329058f2b59bfa5674e9aad754556ec226cb3bacc748ed214"),
            ("check.json", "805d03acb8d533619559f573f745f3bb75551cd1b40b228f6d509dcbc9d72f4b"),
        ],
        printed: r#"1-fixtur 2474 lines; deepest -13.5 ; rapids in stock []
2-framsida 8323 lines; deepest -21.0 ; rapids in stock []
3-baksida 5487 lines; deepest -10.75 ; rapids in stock []
4-spar 575 lines; deepest -11.5 ; rapids in stock []
{
 "dag front": {
  "max_gouge": -0.0,
  "cells_gouged": 0,
  "left_over_cells": 0,
  "left_max": 0.255
 },
 "dag back": {
  "max_gouge": 0.0,
  "cells_gouged": 0,
  "left_over_cells": 0,
  "left_max": 0.0
 },
 "dag through": {
  "open": 0.9955,
  "wrongly_open": 0
 },
 "fals front": {
  "max_gouge": 0.0,
  "cells_gouged": 0,
  "left_over_cells": 0,
  "left_max": 0.172
 },
 "fals back": {
  "max_gouge": 0.0,
  "cells_gouged": 0,
  "left_over_cells": 64,
  "left_max": 4.25
 },
 "fals through": {
  "open": 0.9952,
  "wrongly_open": 0
 }
}
"#,
    },
    Expected {
        name: "diplomat_slit",
        files: &[
            ("1-fixtur.nc", "e7a19fa8e1b7012d637bd60d26e0c9ef6f284fd7d6115d282501fd34037389bd"),
            ("1-fixtur.job.json", "0ea8e818999eb88deb95dcb12c67e06ef66779080b410adb9f943acf7274b45f"),
            ("2-pom-framsida.nc", "a8cd99e4eb243770b57111d82bb8745dd037ec11fd1d74566e5d1bf8da9108c6"),
            ("2-pom-framsida.job.json", "5e5e0b51eed0e5388c5dc8d601b380e9d59fd13068f60533916f5973af055e13"),
            ("3-pom-baksida.nc", "e3050bc640a94a932c351bbd17f267de79d2a8ae8b2cb703e8da01be37c37578"),
            ("3-pom-baksida.job.json", "47cf7c743842c4af90b01d0d0f3c4e01d224a9a4e3174c58bb8490f438c3dedf"),
            ("4-plywood-framsida.nc", "f4e62d19fa8c845e5c0f691ec19832a4d0ae4b4cf5c672020e54cbc5531dc876"),
            ("4-plywood-framsida.job.json", "41660a4b8c62ec1fa3df211290a15308d07c8366443e512a10f016fdef56e206"),
            ("5-plywood-baksida.nc", "4f32aa2d43e516445aeb7fc8306b81b2c5d809945c423a710d9d9612d67a35fc"),
            ("5-plywood-baksida.job.json", "88caf077aea6491ab7c4f518a3d5e5c63fa32b09f22c8aabe1eb4c3234841840"),
        ],
        printed: r#"1-fixtur 1031 lines, about 1 min, deepest -10.0 rapids in stock []
2-pom-framsida 13296 lines, about 22 min, deepest -21.0 rapids in stock []
3-pom-baksida 5455 lines, about 22 min, deepest -10.0 rapids in stock []
4-plywood-framsida 4456 lines, about 16 min, deepest -19.0 rapids in stock []
5-plywood-baksida 1698 lines, about 14 min, deepest -8.5 rapids in stock []
"#,
    },
    Expected {
        name: "diplomat_split",
        files: &[
            ("1-fixtur.nc", "880c85514b26dc1513a48637e939a9a2344d957da76444991fbf01571f77d9b7"),
            ("1-fixtur.job.json", "c3c6e642d3e9cb8689d18ea3985ecb27d488b2d27231410be9115017b6225f89"),
            ("2-framsida.nc", "fc53dd3405fd6572b5ba03d171817291ec943f32e440a89a95d5e426024ba93c"),
            ("2-framsida.job.json", "eeff63a94f19dd5373906e538760dd61fdca2f745c9bb8b6070289606e88ba85"),
            ("3-baksida.nc", "320f8c7e45973d410744364b596b64ae923c7a2e0f18842174c8a9cf9c4a9415"),
            ("3-baksida.job.json", "31559b2832fc71c55ce48f466fe0e12fd418336948e467e2ccb23f0405f1199d"),
            ("4-spar.nc", "5a5cd114da1a53f329058f2b59bfa5674e9aad754556ec226cb3bacc748ed214"),
            ("4-spar.job.json", "13e8b17f80107ed53d5d618420846d471de48c323a7fa1deea87f3dbf85370c3"),
        ],
        printed: r#"1-fixtur 2474 lines, about 10 min, deepest -13.5 rapids in stock []
2-framsida 20301 lines, about 37 min, deepest -21.0 rapids in stock []
3-baksida 11216 lines, about 39 min, deepest -10.0 rapids in stock []
4-spar 575 lines, about 3 min, deepest -11.5 rapids in stock []
"#,
    },
    Expected {
        name: "diplomat_plan",
        files: &[
            ("1-fixtur.nc", "362990576b3ad11430ca321d1cfeda22e97fab752b1bc72cc6abe7313d405539"),
            ("1-fixtur.job.json", "397ea86c8a1cb48f2b31a795c4f039b172f0998f7b6158d19416081091816f3c"),
            ("2-prov-fram.nc", "9c35e681ee03db20a33fd9b1026486c02c96d7e21f5ee06432981a4c7cf33ca7"),
            ("2-prov-fram.job.json", "9bd7d4ec2e0d8b22a7ac49e77224a329369029addd2fa252a590d82bd0c91b92"),
            ("3-prov-bak.nc", "1a66cd65ad7774950cb1a39a65b02d431bf7d1037224ae3e1dd98b8b94be9e91"),
            ("3-prov-bak.job.json", "29de08677f3e0323f4953736c99dc2382a4610b92161d4a1a1dc1a2ae2f1d2b2"),
            ("4-framsida.nc", "d2c339654d437f2214a694a8716157d512661958f8cb2bc7b08905fd3d17b487"),
            ("4-framsida.job.json", "71789fc0525d30be5f1abd099e06196438c6975714f391ba08b76bdd7f5c5477"),
            ("5-baksida.nc", "e4bd943f7eb020b51e225d9526af9831b9c7bfecce7573bd03a0d56ab3610753"),
            ("5-baksida.job.json", "f3690b990f7bf73f773775fe9995cbd1b9230b457a92ca1da212ec069cad47aa"),
            ("6-spar.nc", "e4f6743d9da55fa7c35e433b2a8e9e691547e9be7c53adc76ca4858f3d2e35fb"),
            ("6-spar.job.json", "79838f51a377782a6762db58a0e291449232dad2c15bfd523b6d3ffe1ded9f3d"),
        ],
        printed: r#"1-fixtur 1610 lines, about 6.5 min, deepest -13.5 rapids in stock []
2-prov-fram 278 lines, about 10.4 min, deepest -12.0 rapids in stock []
3-prov-bak 79 lines, about 2.9 min, deepest -6.5 rapids in stock []
4-framsida 15928 lines, about 36.0 min, deepest -22.5 rapids in stock []
5-baksida 7564 lines, about 32.9 min, deepest -10.0 rapids in stock []
6-spar 51 lines, about 1.8 min, deepest -11.5 rapids in stock []
"#,
    },
];

#[test]
fn files_are_those_of_python() {
    for job in &EXPECTED {
        let files = make(job.name, &[]).unwrap();
        let digests: Vec<(&str, String)> = files.iter().map(|(name, raw)| (name.as_str(), sha256(raw))).collect();
        let expected: Vec<(&str, String)> = job.files.iter().map(|(name, sha)| (*name, sha.to_string())).collect();
        assert_eq!(digests, expected, "{}", job.name);
    }
}

/// The printed lines are the results of the simulation: deepest cut, rapids through stock and minutes.
#[test]
fn simulation_reports_what_python_reports() {
    for job in &EXPECTED {
        let (_, lines) = make_with_summary(job.name, &[]).unwrap();
        assert_eq!(lines, job.printed.lines().collect::<Vec<_>>(), "{}", job.name);
    }
}

#[test]
fn no_rapid_goes_through_stock() {
    for job in &EXPECTED {
        let (files, lines) = make_with_summary(job.name, &[]).unwrap();
        let programs = files.iter().filter(|(name, _)| name.ends_with(".nc")).count();
        let clean = lines.iter().filter(|l| l.ends_with("rapids in stock []")).count();
        assert_eq!(clean, programs, "{}: {lines:#?}", job.name);
    }
}

#[test]
fn arguments_pick_programs_in_their_order() {
    for name in ["diplomat_split", "diplomat_plan"] {
        let all = make(name, &[]).unwrap();
        let last = all[all.len() - 2].0.trim_end_matches(".nc").to_string();
        let picked = make(name, &[last, "1-fixtur".into()]).unwrap();
        assert_eq!(picked, [&all[all.len() - 2..], &all[..2]].concat());
        assert_eq!(make(name, &["9-finns-inte".into()]).unwrap_err().text(), "'9-finns-inte'");
    }
    assert!(make("diplomat", &[]).is_err());
}
