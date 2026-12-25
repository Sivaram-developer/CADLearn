// CADL-added test file (2026-12-21) — not part of upstream CivKit v0.3.0.
// Apache-2.0 licensed test coverage verifying Phase 2.5 DXF preservation enhancements in the
// migrated `civkit-drawing` crate using synthetic ASCII DXF fixtures (not AutoCAD 2027 captures).

//! Phase 2.5 targeted DXF preservation tests against `civkit-drawing`.

use std::f64::consts::TAU;

use civkit_drawing::{
    Budget, EntityKind, ExtendedEntityKind, Limits, Note, ReadError, read_dxf, read_dxf_with,
};

fn read_ok(dxf: &str) -> civkit_drawing::Drawing {
    let budget = Budget::new(Limits::DEFAULT_BUDGET_BYTES);
    read_dxf(dxf.as_bytes(), &budget).expect("expected valid DXF")
}

fn read_err(dxf: &str, limits: Limits) -> ReadError {
    let budget = Budget::new(Limits::DEFAULT_BUDGET_BYTES);
    read_dxf_with(dxf.as_bytes(), &budget, &limits).expect_err("expected DXF error")
}

fn approx(actual: f64, expected: f64, tol: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: expected {expected}, got {actual}"
    );
}

#[test]
fn hatch_preserves_source_handles_and_distinguishes_absent_empty_and_malformed() {
    let dxf = "\
0\nSECTION\n2\nENTITIES\n\
0\nHATCH\n5\nA1\n8\nH_VALID\n10\n0\n20\n0\n30\n0\n2\nANSI31\n70\n0\n71\n1\n91\n1\n\
92\n2\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n10\n10\n0\n20\n10\n\
97\n2\n330\n1A\n330\n2B\n75\n0\n76\n1\n52\n45.0\n41\n2.5\n77\n0\n78\n1\n53\n99.0\n41\n99.0\n\
0\nHATCH\n5\nA2\n8\nH_ABSENT\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n91\n1\n\
92\n2\n72\n0\n73\n1\n93\n3\n10\n0\n20\n0\n10\n5\n20\n0\n10\n0\n20\n5\n75\n0\n\
0\nHATCH\n5\nA3\n8\nH_EMPTY\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n71\n0\n91\n1\n\
92\n2\n72\n0\n73\n1\n93\n3\n10\n0\n20\n0\n10\n5\n20\n0\n10\n0\n20\n5\n97\n0\n75\n0\n\
0\nHATCH\n5\nA4\n8\nH_NEG\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n91\n1\n\
92\n2\n72\n0\n73\n1\n93\n3\n10\n0\n20\n0\n10\n5\n20\n0\n10\n0\n20\n5\n97\n-1\n330\n1F\n75\n0\n\
0\nHATCH\n5\nA5\n8\nH_MISMATCH\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n91\n1\n\
92\n2\n72\n0\n73\n1\n93\n3\n10\n0\n20\n0\n10\n5\n20\n0\n10\n0\n20\n5\n97\n2\n330\n1C\n330\nNOTHEX\n75\n0\n\
0\nENDSEC\n0\nEOF\n";

    let drawing = read_ok(dxf);
    assert_eq!(drawing.entities().len(), 5);

    // A1: valid handles + metadata unaffected by group 78 pattern lines.
    let e0 = &drawing.entities()[0];
    assert_eq!(e0.handle, Some(0xA1));
    let EntityKind::Hatch(h0) = &e0.kind else {
        panic!("expected HATCH");
    };
    assert_eq!(h0.associativity, Some(true));
    assert_eq!(h0.pattern_type, Some(1));
    assert_eq!(h0.pattern_angle_deg, Some(45.0));
    assert_eq!(h0.pattern_scale, Some(2.5));
    let p0 = &h0.paths[0];
    assert_eq!(p0.source_handles_declared, Some(2));
    assert_eq!(
        p0.source_handles.as_deref().map(|s| s.to_vec()),
        Some(vec![0x1A, 0x2B])
    );
    assert!(!p0.source_handles_malformed);

    // A2: group 97 absent => None.
    let EntityKind::Hatch(h1) = &drawing.entities()[1].kind else {
        panic!("expected HATCH");
    };
    assert_eq!(h1.associativity, None);
    assert_eq!(h1.pattern_scale, None);
    assert_eq!(h1.pattern_angle_deg, None);
    assert_eq!(h1.paths[0].source_handles_declared, None);
    assert!(h1.paths[0].source_handles.is_none());
    assert!(!h1.paths[0].source_handles_malformed);

    // A3: group 97=0 => Some([]).
    let EntityKind::Hatch(h2) = &drawing.entities()[2].kind else {
        panic!("expected HATCH");
    };
    assert_eq!(h2.associativity, Some(false));
    assert_eq!(h2.paths[0].source_handles_declared, Some(0));
    assert_eq!(
        h2.paths[0].source_handles.as_deref().map(|s| s.len()),
        Some(0)
    );
    assert!(!h2.paths[0].source_handles_malformed);

    // A4: negative count => malformed note, source_handles None.
    let EntityKind::Hatch(h3) = &drawing.entities()[3].kind else {
        panic!("expected HATCH");
    };
    assert_eq!(h3.paths[0].source_handles_declared, None);
    assert!(h3.paths[0].source_handles.is_none());
    assert!(h3.paths[0].source_handles_malformed);

    // A5: non-hex handle => valid handle retained, malformed flag & note set.
    let EntityKind::Hatch(h4) = &drawing.entities()[4].kind else {
        panic!("expected HATCH");
    };
    assert_eq!(h4.paths[0].source_handles_declared, Some(2));
    assert_eq!(
        h4.paths[0].source_handles.as_deref().map(|s| s.to_vec()),
        Some(vec![0x1C])
    );
    assert!(h4.paths[0].source_handles_malformed);

    let malformed_handles: Vec<Option<u64>> = drawing
        .notes()
        .iter()
        .filter_map(|n| match n {
            Note::HatchSourceHandlesMalformed { handle } => Some(*handle),
            _ => None,
        })
        .collect();
    assert_eq!(malformed_handles, vec![Some(0xA4), Some(0xA5)]);
}

#[test]
fn hatch_excessive_source_handle_count_respects_vertex_limit() {
    let dxf = "\
0\nSECTION\n2\nENTITIES\n\
0\nHATCH\n5\nB1\n8\n0\n10\n0\n20\n0\n30\n0\n2\nSOLID\n70\n1\n91\n1\n\
92\n2\n72\n0\n73\n1\n93\n3\n10\n0\n20\n0\n10\n1\n20\n0\n10\n0\n20\n1\n97\n999\n75\n0\n\
0\nENDSEC\n0\nEOF\n";
    let limits = Limits {
        max_vertices: 8,
        ..Limits::default()
    };
    let err = read_err(dxf, limits);
    assert!(matches!(err, ReadError::TooManyVertices { limit: 8, .. }));
}

#[test]
fn ellipse_preserves_fields_and_rejects_non_finite_values() {
    let dxf = format!(
        "0\nSECTION\n2\nENTITIES\n\
0\nELLIPSE\n5\nE1\n8\nCURVES\n10\n5\n20\n6\n30\n1\n11\n10\n21\n0\n31\n0\n40\n0.5\n41\n0\n42\n{TAU}\n\
0\nELLIPSE\n5\nE2\n8\nCURVES\n\
0\nENDSEC\n0\nEOF\n"
    );
    let drawing = read_ok(&dxf);
    assert_eq!(drawing.extended_entities().len(), 2);
    let ExtendedEntityKind::Ellipse(full) = &drawing.extended_entities()[0].kind else {
        panic!("expected ELLIPSE");
    };
    let c = full.center.expect("center");
    approx(c.x, 5.0, 1e-12, "cx");
    approx(c.y, 6.0, 1e-12, "cy");
    approx(c.z, 1.0, 1e-12, "cz");
    let m = full.major_axis.expect("major");
    approx(m.x, 10.0, 1e-12, "mx");
    approx(full.ratio.expect("ratio"), 0.5, 1e-12, "ratio");
    approx(full.start_param.expect("start"), 0.0, 1e-12, "start");
    approx(full.end_param.expect("end"), TAU, 1e-12, "end");

    // Bare stub keeps missing optional fields None (no fabrication).
    let ExtendedEntityKind::Ellipse(stub) = &drawing.extended_entities()[1].kind else {
        panic!("expected ELLIPSE stub");
    };
    assert!(stub.center.is_none());
    assert!(stub.major_axis.is_none());
    assert!(stub.ratio.is_none());
    assert!(stub.start_param.is_none());
    assert!(stub.end_param.is_none());

    // Compatibility: ELLIPSE still counted in Drawing::unsupported().
    assert_eq!(drawing.unsupported(), vec![("ELLIPSE", "CURVES", 2)]);

    // Non-finite rejected cleanly.
    let nan = "0\nSECTION\n2\nENTITIES\n0\nELLIPSE\n5\nE3\n8\n0\n40\nNaN\n0\nENDSEC\n0\nEOF\n";
    let err = read_err(nan, Limits::default());
    assert!(matches!(err, ReadError::NonFinite { code: 40, .. }));
}

#[test]
fn spline_preserves_counts_arrays_and_rejects_excessive_counts_and_nan() {
    let dxf = "\
0\nSECTION\n2\nENTITIES\n\
0\nSPLINE\n5\nC1\n8\nSP\n70\n13\n71\n2\n72\n6\n73\n3\n74\n0\n\
40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n40\n1\n\
41\n1\n41\n0.707\n41\n1\n\
10\n0\n20\n0\n30\n0\n10\n10\n20\n10\n30\n0\n10\n20\n20\n0\n30\n0\n\
12\n1\n22\n1\n32\n0\n13\n1\n23\n-1\n33\n0\n\
0\nSPLINE\n5\nC2\n8\nSP\n70\n8\n71\n3\n72\n4\n73\n2\n74\n2\n\
11\n0\n21\n0\n31\n0\n11\n5\n21\n2\n31\n0\n\
0\nSPLINE\n5\nC3\n8\nSP\n72\n-2\n10\n1\n20\n2\n\
0\nENDSEC\n0\nEOF\n";

    let drawing = read_ok(dxf);
    assert_eq!(drawing.extended_entities().len(), 3);

    let ExtendedEntityKind::Spline(s0) = &drawing.extended_entities()[0].kind else {
        panic!("expected SPLINE");
    };
    assert_eq!(s0.flags, Some(13));
    assert_eq!(s0.degree, Some(2));
    assert_eq!(s0.knots.len(), 6);
    assert_eq!(s0.weights.len(), 3);
    assert_eq!(s0.control_points.len(), 3);
    assert!(s0.fit_points.is_empty());
    assert!(s0.start_tangent.is_some());
    assert!(s0.end_tangent.is_some());
    assert!(!s0.malformed_counts);

    let ExtendedEntityKind::Spline(s1) = &drawing.extended_entities()[1].kind else {
        panic!("expected SPLINE");
    };
    assert_eq!(s1.declared_knots, Some(4));
    assert_eq!(s1.knots.len(), 0);
    assert_eq!(s1.fit_points.len(), 2);
    assert!(s1.malformed_counts);

    let ExtendedEntityKind::Spline(s2) = &drawing.extended_entities()[2].kind else {
        panic!("expected SPLINE");
    };
    assert_eq!(s2.declared_knots, None);
    assert!(s2.malformed_counts);

    let mismatch_handles: Vec<Option<u64>> = drawing
        .notes()
        .iter()
        .filter_map(|n| match n {
            Note::SplineCountMismatch { handle } => Some(*handle),
            _ => None,
        })
        .collect();
    assert_eq!(mismatch_handles, vec![Some(0xC2), Some(0xC3)]);

    // Excessive declared count rejected under max_vertices.
    let huge = "0\nSECTION\n2\nENTITIES\n0\nSPLINE\n8\n0\n73\n9999\n0\nENDSEC\n0\nEOF\n";
    let err = read_err(
        huge,
        Limits {
            max_vertices: 16,
            ..Limits::default()
        },
    );
    assert!(matches!(err, ReadError::TooManyVertices { limit: 16, .. }));

    // Non-finite coordinate rejected cleanly.
    let nan = "0\nSECTION\n2\nENTITIES\n0\nSPLINE\n8\n0\n10\ninf\n20\n0\n0\nENDSEC\n0\nEOF\n";
    let err = read_err(nan, Limits::default());
    assert!(matches!(err, ReadError::NonFinite { code: 10, .. }));

    // Malformed coordinate order (20 before 10) rejected cleanly without panic.
    let orphan_y = "0\nSECTION\n2\nENTITIES\n0\nSPLINE\n8\n0\n20\n5\n0\nENDSEC\n0\nEOF\n";
    let err = read_err(orphan_y, Limits::default());
    assert!(matches!(err, ReadError::Malformed { .. }));

    // Rational weights count mismatch sets malformed_counts and emits note.
    let bad_weights = "\
0\nSECTION\n2\nENTITIES\n0\nSPLINE\n5\nC4\n8\nSP\n70\n4\n71\n2\n\
73\n2\n10\n0\n20\n0\n10\n5\n20\n5\n41\n1.0\n0\nENDSEC\n0\nEOF\n";
    let d_w = read_ok(bad_weights);
    let ExtendedEntityKind::Spline(sw) = &d_w.extended_entities()[0].kind else {
        panic!("expected SPLINE");
    };
    assert!(sw.malformed_counts);
    assert!(
        d_w.notes()
            .iter()
            .any(|n| matches!(n, Note::SplineCountMismatch { handle: Some(0xC4) }))
    );
}

#[test]
fn dimension_extra_fields_and_dimlfac_are_preserved_separately() {
    let dxf = "\
0\nSECTION\n2\nHEADER\n9\n$DIMLFAC\n40\n2.5\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nDIMENSION\n5\nD1\n8\nDIM\n2\n*D1\n3\nARCH-25\n70\n32\n42\n25.0\n50\n15.0\n1\nCUSTOM\n\
10\n1\n20\n2\n30\n3\n11\n4\n21\n5\n31\n6\n13\n0\n23\n0\n33\n0\n14\n10\n24\n0\n34\n0\n\
15\n7\n25\n8\n35\n9\n16\n11\n26\n12\n36\n13\n\
0\nDIMENSION\n5\nD2\n8\nDIM\n70\n0\n13\n0\n23\n0\n33\n0\n14\n5\n24\n0\n34\n0\n\
0\nENDSEC\n0\nEOF\n";
    let drawing = read_ok(dxf);
    assert_eq!(drawing.dimlfac(), Some(2.5));

    let EntityKind::Dimension(d1) = &drawing.entities()[0].kind else {
        panic!("expected DIMENSION");
    };
    assert_eq!(d1.measurement, Some(25.0));
    assert_eq!(d1.text.as_deref(), Some("CUSTOM"));
    assert_eq!(d1.rotation_deg, Some(15.0));
    assert_eq!(d1.dim_style.map(|id| drawing.name(id)), Some("ARCH-25"));
    assert_eq!(d1.def_point.expect("10").x, 1.0);
    assert_eq!(d1.text_midpoint.expect("11").y, 5.0);
    assert_eq!(d1.third_point.expect("15").z, 9.0);
    assert_eq!(d1.fourth_point.expect("16").x, 11.0);

    let EntityKind::Dimension(d2) = &drawing.entities()[1].kind else {
        panic!("expected DIMENSION");
    };
    assert!(d2.measurement.is_none());
    assert!(d2.text.is_none());
    assert!(d2.def_point.is_none());
    assert!(d2.text_midpoint.is_none());
    assert!(d2.third_point.is_none());
    assert!(d2.fourth_point.is_none());
    assert!(d2.rotation_deg.is_none());
    assert!(d2.dim_style.is_none());

    // Duplicate $DIMLFAC header entry is refused rather than silently overwritten.
    let dup = "\
0\nSECTION\n2\nHEADER\n9\n$DIMLFAC\n40\n1.0\n9\n$DIMLFAC\n40\n2.0\n0\nENDSEC\n0\nEOF\n";
    let err = read_err(dup, Limits::default());
    assert!(matches!(err, ReadError::Malformed { .. }));
}

#[test]
fn mtext_concatenates_chunks_preserves_escapes_and_enforces_string_limit() {
    let dxf = "\
0\nSECTION\n2\nENTITIES\n\
0\nMTEXT\n5\nM1\n8\nNOTES\n7\nROMANS\n10\n2\n20\n3\n30\n0\n40\n2.5\n41\n40\n50\n0.5\n\
11\n0.866\n21\n0.5\n31\n0\n71\n5\n72\n1\n\
3\n{\\fArial;Line 1}\\P\n3\nPart 2\\\\\n1\nEnd}\n\
0\nMTEXT\n5\nM2\n8\nNOTES\n\
0\nENDSEC\n0\nEOF\n";
    let drawing = read_ok(dxf);
    let ExtendedEntityKind::Mtext(m0) = &drawing.extended_entities()[0].kind else {
        panic!("expected MTEXT");
    };
    assert_eq!(
        m0.value.as_deref(),
        Some("{\\fArial;Line 1}\\PPart 2\\\\End}")
    );
    assert_eq!(m0.text_style.map(|id| drawing.name(id)), Some("ROMANS"));
    assert_eq!(m0.attachment_point, Some(5));
    assert_eq!(m0.drawing_direction, Some(1));
    approx(m0.rotation_raw.expect("50"), 0.5, 1e-12, "rot raw");
    assert!(m0.x_axis_dir.is_some());

    let ExtendedEntityKind::Mtext(m1) = &drawing.extended_entities()[1].kind else {
        panic!("expected MTEXT stub");
    };
    assert!(m1.point.is_none());
    assert!(m1.value.is_none());

    // Concatenated chunks exceeding max_string_bytes fail cleanly.
    let big = "\
0\nSECTION\n2\nENTITIES\n0\nMTEXT\n8\n0\n3\n123456\n1\n789012\n0\nENDSEC\n0\nEOF\n";
    let err = read_err(
        big,
        Limits {
            max_string_bytes: 10,
            ..Limits::default()
        },
    );
    assert!(matches!(err, ReadError::StringTooLong { limit: 10, .. }));
}

#[test]
fn layer_and_entity_styling_attributes_are_preserved_without_defaults() {
    let dxf = "\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n\
0\nLAYER\n2\nWALLS\n70\n0\n62\n-3\n6\nDASHED\n370\n35\n\
0\nLAYER\n2\nPLAIN\n70\n0\n\
0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n\
0\nLINE\n5\n1\n8\nWALLS\n62\n1\n420\n16711680\n6\nHIDDEN\n370\n50\n440\n33554496\n\
10\n0\n20\n0\n11\n10\n21\n0\n\
0\nLINE\n5\n2\n8\nPLAIN\n10\n0\n20\n1\n11\n10\n21\n1\n\
0\nENDSEC\n0\nEOF\n";
    let drawing = read_ok(dxf);

    let walls = &drawing.layers()[0];
    assert!(walls.off);
    assert_eq!(walls.color_raw, Some(-3));
    assert_eq!(walls.linetype.map(|id| drawing.name(id)), Some("DASHED"));
    assert_eq!(walls.lineweight, Some(35));

    let plain = &drawing.layers()[1];
    assert!(!plain.off);
    assert_eq!(plain.color_raw, None);
    assert!(plain.linetype.is_none());
    assert_eq!(plain.lineweight, None);

    let s0 = drawing.entities()[0].style;
    assert_eq!(s0.color_aci, Some(1));
    assert_eq!(s0.true_color, Some(0x00FF_0000));
    assert_eq!(s0.linetype.map(|id| drawing.name(id)), Some("HIDDEN"));
    assert_eq!(s0.lineweight, Some(50));
    assert_eq!(s0.transparency, Some(33_554_496));

    let s1 = drawing.entities()[1].style;
    assert_eq!(s1.color_aci, None);
    assert_eq!(s1.true_color, None);
    assert!(s1.linetype.is_none());
    assert_eq!(s1.lineweight, None);
    assert_eq!(s1.transparency, None);
}
