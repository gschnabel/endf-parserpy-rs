//! Parse a real ENDF/B-VIII.1 evaluation (Cu-63, MAT 2925) and check its
//! structure. Needs library data; see `tests/common/mod.rs`.

mod common;

use endf::value::EndfValue;

#[test]
#[ignore = "needs ENDF/B data: set ENDF_DIR"]
fn test_parse_real_cu63_file() {
    let path = common::library_file(&common::neutron_dir(), "n-029_Cu_063.endf");
    // nofail = false: every section must parse with its recipe.
    let data = common::library_parser(false, false).parse_file(&path).expect("Cu-63 must parse");

    assert!(common::raw_sections(&data).is_empty());
    let mf1 = data.get_path("1/451").expect("MF1/MT451");
    assert_eq!(mf1.get("MAT").and_then(|v| v.as_int()), Some(2925));
    assert_eq!(mf1.get("ZA").and_then(|v| v.as_float()), Some(29063.0));
    assert_eq!(data.get_path("0/0/TAPEDESCR").and_then(|v| v.as_str()).map(str::trim), Some("ENDF/B-VIII.1"));

    // The section directory in MF1/MT451 lists every section in the file.
    let nxc = mf1.get("NXC").and_then(|v| v.as_int()).unwrap() as usize;
    let sections: usize = data.as_dict().unwrap().iter()
        .filter(|(mf, _)| **mf != endf::value::EndfKey::Int(0))
        .map(|(_, mts)| mts.as_dict().unwrap().len())
        .sum();
    assert_eq!(sections, nxc, "sections in file vs. NXC in the directory");

    // Total cross section: a TAB1 with NP energies and values.
    let mt1 = data.get_path("3/1").expect("MF3/MT1");
    let table = mt1.get("xstable").unwrap();
    let e = table.get("E").and_then(EndfValue::as_list).unwrap();
    let xs = table.get("xs").and_then(EndfValue::as_list).unwrap();
    assert_eq!(e.len(), xs.len());
    assert!(e.len() > 100);
    let energies: Vec<f64> = e.iter().map(|v| v.as_ref().unwrap().as_float().unwrap()).collect();
    assert!(energies.windows(2).all(|w| w[0] <= w[1]), "energies must be sorted");
    assert_eq!(energies[0], 1e-5);
    let emax = mf1.get("EMAX").and_then(|v| v.as_float()).unwrap();
    assert_eq!(emax, 1.5e8, "Cu-63 in ENDF/B-VIII.1 extends to 150 MeV");
    assert_eq!(*energies.last().unwrap(), emax);
}
