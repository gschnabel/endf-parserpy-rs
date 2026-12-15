//! Roundtrip files that failed in earlier versions of the parser. Faster
//! than the full library roundtrip in `bulk_roundtrip_test.rs`.
//! Needs library data; see `tests/common/mod.rs`.

mod common;

use common::Floats;

const PROBLEM_FILES: &[&str] = &[
    "n-003_Li_007.endf",
    "n-005_B_010.endf",
    "n-005_B_011.endf",
    "n-006_C_012.endf",
    "n-008_O_016.endf",
    "n-011_Na_023.endf",
    "n-013_Al_027.endf",
    "n-014_Si_028.endf",
    "n-014_Si_029.endf",
    "n-014_Si_030.endf",
    "n-024_Cr_050.endf",
    "n-024_Cr_052.endf",
    "n-024_Cr_053.endf",
    "n-024_Cr_054.endf",
    "n-026_Fe_054.endf",
    "n-026_Fe_057.endf",
    "n-029_Cu_063.endf",
    "n-008_O_018.endf",
    "n-058_Ce_140.endf",
    "n-058_Ce_142.endf",
    "n-092_U_241.endf",
    "n-093_Np_236m1.endf",
    "n-094_Pu_241.endf",
];

#[test]
#[ignore = "needs ENDF/B data: set ENDF_DIR"]
fn targeted_roundtrip() {
    let dir = common::neutron_dir();
    let files: Vec<_> = PROBLEM_FILES.iter().map(|f| common::library_file(&dir, f)).collect();
    let parser = common::library_parser(false, false);
    let problems = common::check_files(&files, |_, text| match common::roundtrip(&parser, text, Floats::AsWritten) {
        Ok(d) if d.is_empty() => None,
        Ok(d) => Some(d.join("; ")),
        Err(e) => Some(e),
    });
    common::assert_no_problems("targeted roundtrip", files.len(), &problems);
}
