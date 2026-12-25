use digital_analysis::expression::Expression;
use digital_analysis::karnaugh::{
    HeaderSegment, KarnaughError, KarnaughMap, KarnaughPos, MapLayout, VarState, grid_split,
};

fn vars(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

fn var(name: &str) -> Expression {
    Expression::variable(name)
}

fn not(expr: Expression) -> Expression {
    Expression::not(expr)
}

fn and(exprs: &[Expression]) -> Expression {
    Expression::and(exprs.to_vec()).unwrap()
}

fn or(exprs: &[Expression]) -> Expression {
    Expression::or(exprs.to_vec()).unwrap()
}

#[test]
fn grid_split_matches_layout() {
    assert_eq!(grid_split(0), (0, 0));
    assert_eq!(grid_split(1), (0, 1));
    assert_eq!(grid_split(2), (1, 1));
    assert_eq!(grid_split(3), (1, 2));
    assert_eq!(grid_split(4), (2, 2));
    assert_eq!(grid_split(5), (2, 2));
    assert_eq!(grid_split(6), (2, 2));
}

#[test]
fn map_layout_defaults_swaps_and_inverts() {
    let mut layout = MapLayout::new(3);
    assert_eq!(layout.size(), 3);
    assert_eq!(layout.order(), &[0, 1, 2]);
    assert_eq!(layout.index_of(2), Some(2));
    assert!(!layout.get_invert(0));
    assert!(layout.swap_positions(0, 2));
    assert_eq!(layout.order(), &[2, 1, 0]);
    assert_eq!(layout.index_of(2), Some(0));
    assert!(!layout.swap_positions(0, 0));
    assert!(!layout.swap_positions(0, 9));

    layout.toggle_invert(1);
    assert!(layout.get_invert(1));
    layout.set_invert(1, false);
    assert!(!layout.get_invert(1));
    layout.set_invert(2, true);
    assert_eq!(layout.invert_flags(), vec![false, false, true]);

    // Same size keeps the order and inversions.
    layout.check_size(3);
    assert_eq!(layout.order(), &[2, 1, 0]);
    assert!(layout.get_invert(2));
    // Different size resets to identity without inversions.
    layout.check_size(2);
    assert_eq!(layout.order(), &[0, 1]);
    assert_eq!(layout.invert_flags(), vec![false, false]);
}

#[test]
fn map_layout_swap_by_drag_and_drop_matches_java() {
    let mut layout = MapLayout::new(3);
    // Same variable and same inversion: no change.
    assert!(!layout.swap_by_drag_and_drop(VarState::new(0, false), VarState::new(0, false)));
    // Different variables, same inversion: swap only.
    assert!(layout.swap_by_drag_and_drop(VarState::new(0, false), VarState::new(1, false)));
    assert_eq!(layout.order(), &[1, 0, 2]);
    assert_eq!(layout.invert_flags(), vec![false, false, false]);
    // Same variable, different inversion: toggle the position's inversion.
    assert!(layout.swap_by_drag_and_drop(VarState::new(1, false), VarState::new(1, true)));
    assert_eq!(layout.order(), &[1, 0, 2]);
    assert_eq!(layout.invert_flags(), vec![true, false, false]);

    // Different variables and different inversions: destination inversion is
    // toggled so it matches the dragged variable's inversion.
    let mut layout = MapLayout::new(2);
    layout.toggle_invert(1);
    assert!(layout.swap_by_drag_and_drop(VarState::new(0, false), VarState::new(1, true)));
    assert_eq!(layout.order(), &[1, 0]);
    assert_eq!(layout.invert_flags(), vec![false, false]);

    let mut layout = MapLayout::new(2);
    layout.toggle_invert(0);
    assert!(layout.swap_by_drag_and_drop(VarState::new(0, true), VarState::new(1, false)));
    assert_eq!(layout.order(), &[1, 0]);
    assert_eq!(layout.invert_flags(), vec![true, true]);

    // Unknown variables are rejected without panicking.
    assert!(!layout.swap_by_drag_and_drop(VarState::new(0, false), VarState::new(9, false)));
}

#[test]
fn two_variable_layout_and_cell_rows() {
    let v = vars(&["A", "B"]);
    let map = KarnaughMap::new(&v, &Expression::zero(), &MapLayout::new(2)).unwrap();
    assert_eq!(map.rows(), 2);
    assert_eq!(map.columns(), 2);
    assert_eq!(map.header_left().var(), 0);
    assert_eq!(map.header_left().invert(), &[true, false]);
    assert_eq!(map.header_top().var(), 1);
    assert_eq!(map.header_top().invert(), &[true, false]);
    assert!(map.header_right().is_none());
    assert!(map.header_bottom().is_none());
    assert_eq!(map.cells().len(), 4);
    assert_eq!(map.bool_table_row(0, 0), Some(0));
    assert_eq!(map.bool_table_row(0, 1), Some(1));
    assert_eq!(map.bool_table_row(1, 0), Some(2));
    assert_eq!(map.bool_table_row(1, 1), Some(3));
    assert_eq!(
        map.cell(0, 0).unwrap().min_term(),
        &[VarState::new(0, true), VarState::new(1, true)]
    );
    assert_eq!(
        map.cell(1, 1).unwrap().min_term(),
        &[VarState::new(0, false), VarState::new(1, false)]
    );
    assert_eq!(map.find_cell_by_row(2), Some((1, 0)));
    assert_eq!(map.find_cell_by_row(99), None);
    assert!(map.cell(2, 0).is_none());
    assert!(map.cell(0, 2).is_none());

    let mut layout = MapLayout::new(2);
    layout.toggle_invert(0);
    let map = KarnaughMap::new(&v, &Expression::zero(), &layout).unwrap();
    assert_eq!(map.header_left().invert(), &[false, true]);
    assert_eq!(map.bool_table_row(0, 0), Some(2));
    assert_eq!(map.bool_table_row(1, 0), Some(0));
}

#[test]
fn three_variable_layout_and_cell_rows() {
    let v = vars(&["A", "B", "C"]);
    let map = KarnaughMap::new(&v, &Expression::zero(), &MapLayout::new(3)).unwrap();
    assert_eq!(map.rows(), 2);
    assert_eq!(map.columns(), 4);
    assert_eq!(map.header_left().var(), 0);
    assert_eq!(map.header_left().invert(), &[true, false]);
    assert_eq!(map.header_top().var(), 1);
    assert_eq!(map.header_top().invert(), &[true, true, false, false]);
    assert_eq!(map.header_bottom().unwrap().var(), 2);
    assert_eq!(
        map.header_bottom().unwrap().invert(),
        &[true, false, false, true]
    );
    assert!(map.header_right().is_none());
    let expected = [[0, 1, 3, 2], [4, 5, 7, 6]];
    for (row, expected_row) in expected.iter().enumerate() {
        for (col, &row_index) in expected_row.iter().enumerate() {
            assert_eq!(
                map.bool_table_row(row, col),
                Some(row_index),
                "cell ({row},{col})"
            );
        }
    }
}

#[test]
fn four_variable_layout_and_cell_rows() {
    let v = vars(&["A", "B", "C", "D"]);
    let map = KarnaughMap::new(&v, &Expression::zero(), &MapLayout::new(4)).unwrap();
    assert_eq!(map.rows(), 4);
    assert_eq!(map.columns(), 4);
    assert_eq!(map.header_left().var(), 0);
    assert_eq!(map.header_left().invert(), &[true, true, false, false]);
    assert_eq!(map.header_right().unwrap().var(), 1);
    assert_eq!(
        map.header_right().unwrap().invert(),
        &[true, false, false, true]
    );
    assert_eq!(map.header_top().var(), 2);
    assert_eq!(map.header_top().invert(), &[true, true, false, false]);
    assert_eq!(map.header_bottom().unwrap().var(), 3);
    assert_eq!(
        map.header_bottom().unwrap().invert(),
        &[true, false, false, true]
    );
    let gray = [0b00u32, 0b01, 0b11, 0b10];
    for (row, &ab) in gray.iter().enumerate() {
        for (col, &cd) in gray.iter().enumerate() {
            let expected = ((ab << 2) | cd) as usize;
            assert_eq!(
                map.bool_table_row(row, col),
                Some(expected),
                "cell ({row},{col})"
            );
        }
    }
}

#[test]
fn header_segments_match_java_merging() {
    let v = vars(&["A", "B", "C", "D"]);
    let map = KarnaughMap::new(&v, &Expression::zero(), &MapLayout::new(4)).unwrap();
    assert_eq!(
        map.header_left().segments(),
        vec![
            HeaderSegment {
                start: 0,
                len: 2,
                invert: true
            },
            HeaderSegment {
                start: 2,
                len: 2,
                invert: false
            },
        ]
    );
    assert_eq!(
        map.header_right().unwrap().segments(),
        vec![
            HeaderSegment {
                start: 0,
                len: 1,
                invert: true
            },
            HeaderSegment {
                start: 1,
                len: 2,
                invert: false
            },
            HeaderSegment {
                start: 3,
                len: 1,
                invert: true
            },
        ]
    );
    assert_eq!(
        map.header_top().segments(),
        vec![
            HeaderSegment {
                start: 0,
                len: 2,
                invert: true
            },
            HeaderSegment {
                start: 2,
                len: 2,
                invert: false
            },
        ]
    );
    assert_eq!(
        map.header_bottom().unwrap().segments(),
        vec![
            HeaderSegment {
                start: 0,
                len: 1,
                invert: true
            },
            HeaderSegment {
                start: 1,
                len: 2,
                invert: false
            },
            HeaderSegment {
                start: 3,
                len: 1,
                invert: true
            },
        ]
    );
    assert!(!map.header_left().is_no_header_line(-1));
    assert!(!map.header_left().is_no_header_line(3));
    assert!(map.header_left().is_no_header_line(0));
    assert!(map.header_left().is_no_header_line(2));
}

#[test]
fn covers_for_two_variables() {
    let v = vars(&["A", "B"]);
    let layout = MapLayout::new(2);
    let map = KarnaughMap::new(&v, &and(&[var("A"), var("B")]), &layout).unwrap();
    assert_eq!(map.size(), 1);
    let cover = &map.covers()[0];
    assert_eq!(cover.cells(), &[(1, 1)]);
    assert_eq!(cover.pos(), KarnaughPos::new(1, 1, 1, 1));
    assert_eq!(cover.size(), 1);
    assert_eq!(cover.inset(), 0);
    assert_eq!(cover.color_index(), 0);
    assert!(!cover.is_disconnected());
    assert!(!cover.only_edges());
    assert!(!cover.is_vertical_divided());
    assert!(cover.contains(VarState::new(0, false)));
    assert!(cover.contains(VarState::new(1, false)));
    assert_eq!(
        cover.literals(&v),
        vec![("A".to_string(), true), ("B".to_string(), true)]
    );
    assert_eq!(map.cell(1, 1).unwrap().covers(), &[0]);
    assert!(map.cell(1, 1).unwrap().contains_cover(0));
    assert!(map.cell(1, 1).unwrap().is_var_in_min_term(0, false));
    assert!(!map.cell(1, 1).unwrap().is_var_in_min_term(0, true));

    let map = KarnaughMap::new(&v, &and(&[not(var("A")), not(var("B"))]), &layout).unwrap();
    let cover = &map.covers()[0];
    assert_eq!(cover.cells(), &[(0, 0)]);
    assert_eq!(map.bool_table_row(0, 0), Some(0));
    assert!(cover.contains(VarState::new(0, true)));
    assert!(cover.contains(VarState::new(1, true)));

    let map = KarnaughMap::new(&v, &and(&[var("A"), not(var("B"))]), &layout).unwrap();
    let cover = &map.covers()[0];
    assert_eq!(cover.cells(), &[(1, 0)]);
    assert_eq!(map.bool_table_row(1, 0), Some(2));
}

#[test]
fn covers_for_or_and_inset_assignment() {
    let v = vars(&["A", "B"]);
    let map = KarnaughMap::new(&v, &or(&[var("A"), var("B")]), &MapLayout::new(2)).unwrap();
    assert_eq!(map.size(), 2);
    let first = &map.covers()[0];
    let second = &map.covers()[1];
    assert_eq!(first.cells(), &[(1, 0), (1, 1)]);
    assert_eq!(first.pos(), KarnaughPos::new(1, 0, 2, 1));
    assert_eq!(first.inset(), 0);
    assert_eq!(first.color_index(), 0);
    assert_eq!(second.cells(), &[(0, 1), (1, 1)]);
    assert_eq!(second.pos(), KarnaughPos::new(0, 1, 1, 2));
    assert_eq!(second.inset(), 1);
    assert_eq!(second.color_index(), 1);
    assert_eq!(map.cell(1, 1).unwrap().covers(), &[0, 1]);
    assert_eq!(map.cell(1, 0).unwrap().covers(), &[0]);
    assert_eq!(map.cell(0, 1).unwrap().covers(), &[1]);
    assert!(map.cell(0, 0).unwrap().covers().is_empty());
}

#[test]
fn four_variable_disconnected_and_edge_covers() {
    let v = vars(&["A", "B", "C", "D"]);
    let layout = MapLayout::new(4);

    // !D covers columns 0 and 3 across all rows: 8 cells, split vertically.
    let map = KarnaughMap::new(&v, &not(var("D")), &layout).unwrap();
    let cover = &map.covers()[0];
    assert_eq!(cover.size(), 8);
    assert_eq!(cover.pos(), KarnaughPos::new(0, 0, 4, 4));
    assert!(cover.is_disconnected());
    assert!(!cover.only_edges());
    assert!(cover.is_vertical_divided());
    assert_eq!(
        cover.cells(),
        &[
            (0, 0),
            (0, 3),
            (1, 0),
            (1, 3),
            (2, 0),
            (2, 3),
            (3, 0),
            (3, 3)
        ]
    );

    // !B covers rows 0 and 3 across all columns: 8 cells, split horizontally.
    let map = KarnaughMap::new(&v, &not(var("B")), &layout).unwrap();
    let cover = &map.covers()[0];
    assert_eq!(cover.size(), 8);
    assert_eq!(cover.pos(), KarnaughPos::new(0, 0, 4, 4));
    assert!(cover.is_disconnected());
    assert!(!cover.is_vertical_divided());

    // !B & !D covers the four corners: onlyEdges.
    let map = KarnaughMap::new(&v, &and(&[not(var("B")), not(var("D"))]), &layout).unwrap();
    let cover = &map.covers()[0];
    assert_eq!(cover.size(), 4);
    assert_eq!(cover.pos(), KarnaughPos::new(0, 0, 4, 4));
    assert!(cover.is_disconnected());
    assert!(cover.only_edges());
    assert!(!cover.is_vertical_divided());
    assert_eq!(cover.cells(), &[(0, 0), (0, 3), (3, 0), (3, 3)]);
}

#[test]
fn five_variable_multi_grid() {
    let v = vars(&["A", "B", "C", "D", "E"]);
    let layout = MapLayout::new(5);
    let expr = and(&[var("A"), var("B"), var("C"), var("D"), var("E")]);
    let grids = KarnaughMap::new_multi(&v, &expr, &layout).unwrap();
    assert_eq!(grids.len(), 2);
    assert_eq!(grids[0].fixed(), &[("E".to_string(), false)]);
    assert_eq!(grids[1].fixed(), &[("E".to_string(), true)]);
    assert_eq!(grids[0].grid_index(), 0);
    assert_eq!(grids[1].grid_index(), 1);
    assert_eq!(grids[0].grid_count(), 2);
    assert_eq!(grids[0].rows(), 4);
    assert_eq!(grids[0].columns(), 4);
    // The all-ones term only matches the E=1 grid.
    assert_eq!(grids[0].size(), 0);
    assert_eq!(grids[1].size(), 1);
    assert_eq!(grids[1].covers()[0].cells(), &[(2, 2)]);
    assert_eq!(grids[0].bool_table_row(0, 0), Some(0));
    assert_eq!(grids[1].bool_table_row(0, 0), Some(1));
    assert_eq!(grids[0].bool_table_row(2, 2), Some(30));
    assert_eq!(grids[1].bool_table_row(2, 2), Some(31));

    // A term without E applies to both grids.
    let expr = and(&[var("A"), var("B")]);
    let grids = KarnaughMap::new_multi(&v, &expr, &layout).unwrap();
    assert_eq!(grids.len(), 2);
    for grid in &grids {
        assert_eq!(grid.size(), 1);
        let cover = &grid.covers()[0];
        assert_eq!(cover.cells(), &[(2, 0), (2, 1), (2, 2), (2, 3)]);
        assert_eq!(cover.pos(), KarnaughPos::new(2, 0, 4, 1));
    }
    assert_eq!(grids[0].bool_table_row(2, 2), Some(30));
    assert_eq!(grids[1].bool_table_row(2, 2), Some(31));

    // A term with E only matches one grid.
    let expr = and(&[var("E"), var("A")]);
    let grids = KarnaughMap::new_multi(&v, &expr, &layout).unwrap();
    assert_eq!(grids[0].size(), 0);
    assert_eq!(grids[1].size(), 1);
    let cover = &grids[1].covers()[0];
    assert_eq!(cover.size(), 8);
    assert_eq!(cover.pos(), KarnaughPos::new(2, 0, 4, 2));
    assert!(cover.cells().contains(&(2, 0)));
    assert!(cover.cells().contains(&(3, 3)));
    assert!(!cover.cells().contains(&(0, 0)));
}

#[test]
fn six_variable_multi_grid() {
    let v = vars(&["A", "B", "C", "D", "E", "F"]);
    let layout = MapLayout::new(6);
    let expr = and(&[var("A"), var("B"), var("C"), var("D"), var("E"), var("F")]);
    let grids = KarnaughMap::new_multi(&v, &expr, &layout).unwrap();
    assert_eq!(grids.len(), 4);
    assert_eq!(
        grids[0].fixed(),
        &[("E".to_string(), false), ("F".to_string(), false)]
    );
    assert_eq!(
        grids[1].fixed(),
        &[("E".to_string(), false), ("F".to_string(), true)]
    );
    assert_eq!(
        grids[2].fixed(),
        &[("E".to_string(), true), ("F".to_string(), false)]
    );
    assert_eq!(
        grids[3].fixed(),
        &[("E".to_string(), true), ("F".to_string(), true)]
    );
    for (index, grid) in grids.iter().enumerate() {
        assert_eq!(grid.grid_index(), index);
        assert_eq!(grid.grid_count(), 4);
    }
    assert_eq!(grids[3].size(), 1);
    assert_eq!(grids[3].covers()[0].cells(), &[(2, 2)]);
    assert_eq!(grids[0].bool_table_row(2, 2), Some(60));
    assert_eq!(grids[1].bool_table_row(2, 2), Some(61));
    assert_eq!(grids[2].bool_table_row(2, 2), Some(62));
    assert_eq!(grids[3].bool_table_row(2, 2), Some(63));
}

#[test]
fn layout_reorder_and_invert() {
    let v = vars(&["A", "B", "C"]);
    let mut layout = MapLayout::new(3);
    assert!(layout.swap_positions(0, 2));
    let map = KarnaughMap::new(&v, &Expression::zero(), &layout).unwrap();
    assert_eq!(map.header_left().var(), 2);
    assert_eq!(map.header_top().var(), 1);
    assert_eq!(map.header_bottom().unwrap().var(), 0);
    assert_eq!(map.bool_table_row(0, 0), Some(0));
    assert_eq!(map.bool_table_row(0, 1), Some(4));
    assert_eq!(map.bool_table_row(0, 2), Some(6));
    assert_eq!(map.bool_table_row(0, 3), Some(2));
    assert_eq!(map.bool_table_row(1, 0), Some(1));

    layout.toggle_invert(0);
    let map = KarnaughMap::new(&v, &Expression::zero(), &layout).unwrap();
    assert_eq!(map.header_left().invert(), &[false, true]);
    assert_eq!(map.bool_table_row(0, 0), Some(1));
    assert_eq!(map.bool_table_row(1, 0), Some(0));
}

#[test]
fn five_variable_fixed_invert() {
    let v = vars(&["A", "B", "C", "D", "E"]);
    let mut layout = MapLayout::new(5);
    layout.toggle_invert(4);
    let grids = KarnaughMap::new_multi(&v, &Expression::zero(), &layout).unwrap();
    assert_eq!(grids.len(), 2);
    assert_eq!(grids[0].fixed(), &[("E".to_string(), true)]);
    assert_eq!(grids[1].fixed(), &[("E".to_string(), false)]);
    assert_eq!(grids[0].bool_table_row(0, 0), Some(1));
    assert_eq!(grids[1].bool_table_row(0, 0), Some(0));
}

#[test]
fn constants_produce_no_covers() {
    let v = vars(&["A", "B"]);
    let layout = MapLayout::new(2);
    assert_eq!(
        KarnaughMap::new(&v, &Expression::zero(), &layout)
            .unwrap()
            .size(),
        0
    );
    assert_eq!(
        KarnaughMap::new(&v, &Expression::one(), &layout)
            .unwrap()
            .size(),
        0
    );
}

#[test]
fn layout_size_mismatch_is_normalized() {
    let v = vars(&["A", "B", "C"]);
    let map = KarnaughMap::new(&v, &Expression::zero(), &MapLayout::new(2)).unwrap();
    assert_eq!(map.header_left().var(), 0);
    assert_eq!(map.header_top().var(), 1);
    assert_eq!(map.header_bottom().unwrap().var(), 2);
}

#[test]
fn errors_match_java_messages() {
    let v2 = vars(&["A", "B"]);
    let layout2 = MapLayout::new(2);
    assert_eq!(
        KarnaughMap::new(&vars(&["A"]), &Expression::zero(), &MapLayout::new(1)).unwrap_err(),
        KarnaughError::too_many_vars()
    );
    assert_eq!(
        KarnaughMap::new(
            &vars(&["A", "B", "C", "D", "E"]),
            &Expression::zero(),
            &MapLayout::new(5)
        )
        .unwrap_err(),
        KarnaughError::too_many_vars()
    );
    assert_eq!(
        KarnaughMap::new_multi(&vars(&["A"]), &Expression::zero(), &MapLayout::new(1)).unwrap_err(),
        KarnaughError::too_many_vars()
    );
    assert_eq!(
        KarnaughMap::new_multi(
            &vars(&["A", "B", "C", "D", "E", "F", "G"]),
            &Expression::zero(),
            &MapLayout::new(7)
        )
        .unwrap_err(),
        KarnaughError::too_many_vars()
    );
    assert_eq!(
        KarnaughMap::new(&v2, &Expression::xor(var("A"), var("B")), &layout2).unwrap_err(),
        KarnaughError::invalid_expression()
    );
    assert_eq!(
        KarnaughMap::new(&v2, &not(and(&[var("A"), var("B")])), &layout2).unwrap_err(),
        KarnaughError::invalid_expression()
    );
    assert_eq!(
        KarnaughMap::new(&v2, &var("C"), &layout2).unwrap_err(),
        KarnaughError::invalid_expression()
    );
    let nested_or = Expression::Or(vec![Expression::Or(vec![var("A"), var("B")]), var("A")]);
    assert_eq!(
        KarnaughMap::new(&v2, &nested_or, &layout2).unwrap_err(),
        KarnaughError::invalid_expression()
    );
    assert_eq!(
        KarnaughError::too_many_vars().message,
        "Too many variables!"
    );
    assert_eq!(
        KarnaughError::invalid_expression().message,
        "Invalid expression!"
    );
}
