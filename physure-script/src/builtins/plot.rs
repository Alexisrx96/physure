use physure_core::error::{PhysureError, PhysureResult};
use physure_core::units::parser::Parser as UnitParser;
use crate::value::PhsValue;
use crate::interpreter::PhsInterpreter;
use super::preprocess_symbolic_expression;

#[cfg(test)]
pub(crate) fn eval_plot_builtin(name: &str, args: &[PhsValue], interpreter: &PhsInterpreter) -> PhysureResult<Option<PhsValue>> {
    let empty_env = std::collections::HashMap::new();
    eval_plot_builtin_with_kwargs(name, args, &[], interpreter, &empty_env)
}

pub(crate) fn eval_plot_builtin_with_kwargs(
    name: &str,
    args: &[PhsValue],
    kwargs: &[(String, PhsValue)],
    interpreter: &PhsInterpreter,
    env: &std::collections::HashMap<String, PhsValue>,
) -> PhysureResult<Option<PhsValue>> {
    match name {
        "plot" => match args {
            [PhsValue::String(formula), PhsValue::String(variable), lo, hi] => {
                let bound = |value: &PhsValue| super::dimensions::plain_number(value)
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| PhysureError::Generic("plot requires finite dimensionless limits".into()));
                let mut local = env.clone();
                local.remove(variable);
                let expression = preprocess_symbolic_expression(formula, interpreter, &local)?;
                let program = crate::parser::parse_phs(&expression)?;
                let [crate::ast::Statement::Expr(expr)] = program.statements.as_slice() else {
                    return Err(PhysureError::Generic("plot expects one expression".into()));
                };
                let mut xs = Vec::new();
                let mut ys = Vec::new();
                for x in grid(bound(lo)?, bound(hi)?, 101) {
                    xs.push(PhsValue::Number(x));
                    local.insert(variable.clone(), PhsValue::Number(x));
                    ys.push(interpreter.eval_expr(expr, &local)?);
                }
                plot_2d(&[PhsValue::Vector(xs), PhsValue::Vector(ys), args[0].clone()])
            }
            _ => plot_2d(args),
        },
        "plot3d" | "export3d" | "export_3d" => plot_3d(name, args, kwargs, interpreter, env),
        "plot_field" => plot_field(args, interpreter, env),
        "plot_nd" => plot_nd(args),
        _ => Ok(None),
    }
}

fn plot_value(title: String, x_unit: &str, y_unit: &str, ascii: String, svg: String) -> Option<PhsValue> {
    Some(PhsValue::Plot(crate::value::PlotData {
        title,
        x_unit: x_unit.to_string(),
        y_unit: y_unit.to_string(),
        ascii,
        svg,
    }))
}

fn plot_2d(args: &[PhsValue]) -> PhysureResult<Option<PhsValue>> {
    if args.is_empty() {
        return Err(PhysureError::Generic("plot expects at least 1 argument".into()));
    }
    let title = match args.get(2) {
        Some(PhsValue::String(s)) => s.clone(),
        _ => "Physure Live Plot".to_string(),
    };

    let ((x_arr, x_unit, ux), (y_arr, y_unit, uy)) = if args.len() >= 2 {
        (extract_vec_f64_and_unit(&args[0])?, extract_vec_f64_and_unit(&args[1])?)
    } else {
        let (y_a, y_u, uy) = extract_vec_f64_and_unit(&args[0])?;
        let x_a: Vec<f64> = (0..y_a.len()).map(|i| i as f64).collect();
        ((x_a, String::new(), vec![0.0; y_a.len()]), (y_a, y_u, uy))
    };

    if x_arr.len() != y_arr.len() || x_arr.is_empty() {
        return Err(PhysureError::Generic("plot requires equally sized, non-empty axes".into()));
    }
    let ascii_plot = draw_ascii_plot(&x_arr, &y_arr, &title, &x_unit, &y_unit);
    let svg_plot = draw_svg_plot(&x_arr, &y_arr, &ux, &uy, &title, &x_unit, &y_unit);
    Ok(plot_value(title, &x_unit, &y_unit, ascii_plot, svg_plot))
}

/// What a `plot3d` or `export3d` call asks for: the ranges and units of x and y, the title, the file and its format.
struct SurfaceRequest {
    x_min: f64,
    x_max: f64,
    x_unit: String,
    y_min: f64,
    y_max: f64,
    y_unit: String,
    title: String,
    filename: String,
    format_name: String,
}

impl SurfaceRequest {
    fn read(name: &str, args: &[PhsValue], kwargs: &[(String, PhsValue)]) -> PhysureResult<Self> {
        let mut req = SurfaceRequest {
            x_min: -2.0,
            x_max: 2.0,
            x_unit: "m".to_string(),
            y_min: -2.0,
            y_max: 2.0,
            y_unit: "m".to_string(),
            title: "3D Surface Plot".to_string(),
            filename: "plot_3d.stl".to_string(),
            format_name: "stl".to_string(),
        };
        for (k, v) in kwargs {
            match (k.as_str(), v) {
                ("x" | "x_range", _) => read_range(v, &mut req.x_min, &mut req.x_max, &mut req.x_unit)?,
                ("y" | "y_range", _) => read_range(v, &mut req.y_min, &mut req.y_max, &mut req.y_unit)?,
                ("title", PhsValue::String(s)) => req.title = s.clone(),
                ("file" | "filename", PhsValue::String(s)) => req.set_filename(s),
                ("format", PhsValue::String(s)) => req.format_name = s.clone(),
                _ => {}
            }
        }
        if let Some(PhsValue::String(s)) = args.get(1) {
            if name == "plot3d" {
                req.title = s.clone();
            } else {
                req.set_filename(s);
            }
        }
        if let Some(PhsValue::String(s)) = args.get(2) {
            if name != "plot3d" {
                req.format_name = s.clone();
            }
        }
        Ok(req)
    }

    /// The file to write; its extension, if it has one, is the format.
    fn set_filename(&mut self, filename: &str) {
        self.filename = filename.to_string();
        if filename.contains('.') {
            self.format_name = filename.split('.').last().unwrap_or("stl").to_string();
        }
    }
}

/// A `start .. end` range: its ends, both in the unit of the start when it is a quantity (`0 m .. 300 cm` runs to 3,
/// not 300).
fn read_range(v: &PhsValue, min: &mut f64, max: &mut f64, unit: &mut String) -> PhysureResult<()> {
    let PhsValue::Range(start, end) = v else {
        return Ok(());
    };
    match start.as_ref() {
        PhsValue::Quantity(q) => {
            *min = q.value.mean();
            *unit = q.unit.__repr__();
        }
        PhsValue::Number(n) => *min = *n,
        _ => {}
    }
    if matches!(end.as_ref(), PhsValue::Quantity(_) | PhsValue::Number(_)) {
        *max = crate::interpreter::helpers::range_end_in_start_unit(start, end)?;
    }
    Ok(())
}

/// `steps` evenly spaced values from `min` to `max`.
fn grid(min: f64, max: f64, steps: usize) -> Vec<f64> {
    (0..steps).map(|i| min + (i as f64) * (max - min) / ((steps - 1) as f64)).collect()
}

/// A height of the surface as a number, noting the unit of the first one that has a unit.
fn height_value(value: PhsValue, z_unit: &mut String) -> f64 {
    match value {
        PhsValue::Quantity(q) => {
            if z_unit.is_empty() {
                *z_unit = q.unit.__repr__();
            }
            q.value.mean()
        }
        PhsValue::Number(n) => n,
        _ => 0.0,
    }
}

/// The heights of a function `fn P(x, y)` over the grid (a row of x for each y), and their unit.
fn sample_function(
    func: &crate::ast::FunctionDefNode,
    x_grid: &[f64],
    y_grid: &[f64],
    x_unit: &str,
    y_unit: &str,
    interpreter: &PhsInterpreter,
    env: &std::collections::HashMap<String, PhsValue>,
) -> PhysureResult<(Vec<f64>, String)> {
    let x_q_unit = UnitParser::parse_expression(x_unit).ok();
    let y_q_unit = UnitParser::parse_expression(y_unit).ok();
    let argument = |value: f64, unit: &Option<physure_core::units::RationalUnit>| match unit {
        Some(u) => PhsValue::Quantity(physure_core::quantity::Quantity::new_scalar(value, 0.0, u.clone(), None, None)),
        None => PhsValue::Number(value),
    };
    let mut z_grid = Vec::with_capacity(x_grid.len() * y_grid.len());
    let mut z_unit = String::new();
    for y in y_grid {
        for x in x_grid {
            let args = vec![argument(*x, &x_q_unit), argument(*y, &y_q_unit)];
            let res = interpreter.call_function_node(func, args, env)?;
            z_grid.push(height_value(res, &mut z_unit));
        }
    }
    Ok((z_grid, z_unit))
}

/// The heights of an expression in `x` and `y` over the grid, and their unit; a point it cannot evaluate at is 0.
fn sample_expression(
    expr_str: &str,
    x_grid: &[f64],
    y_grid: &[f64],
    interpreter: &PhsInterpreter,
    env: &std::collections::HashMap<String, PhsValue>,
) -> PhysureResult<(Vec<f64>, String)> {
    let inlined = preprocess_symbolic_expression(expr_str, interpreter, env)?;
    let program = crate::parser::parse_phs(&inlined)?;
    let expr = match program.statements.first() {
        Some(crate::ast::Statement::Expr(e)) => e.clone(),
        Some(crate::ast::Statement::Assignment(node)) => node.value.clone(),
        _ => return Err(PhysureError::Generic("Failed to parse 3D expression".into())),
    };
    let mut z_grid = Vec::with_capacity(x_grid.len() * y_grid.len());
    let mut z_unit = String::new();
    for y in y_grid {
        for x in x_grid {
            let mut local_env = env.clone();
            local_env.insert("x".to_string(), PhsValue::Number(*x));
            local_env.insert("y".to_string(), PhsValue::Number(*y));
            let value = interpreter.eval_expr(&expr, &local_env).unwrap_or(PhsValue::None);
            z_grid.push(height_value(value, &mut z_unit));
        }
    }
    Ok((z_grid, z_unit))
}

fn plot_3d(
    name: &str,
    args: &[PhsValue],
    kwargs: &[(String, PhsValue)],
    interpreter: &PhsInterpreter,
    env: &std::collections::HashMap<String, PhsValue>,
) -> PhysureResult<Option<PhsValue>> {
    let mut req = SurfaceRequest::read(name, args, kwargs)?;

    let steps = 25;
    let x_grid = grid(req.x_min, req.x_max, steps);
    let y_grid = grid(req.y_min, req.y_max, steps);

    let (z_grid, z_unit) = match args.first() {
        Some(PhsValue::Function(func)) => {
            if req.title == "3D Surface Plot" {
                req.title = format!(
                    "3D Surface: fn {}({}, {})",
                    func.name,
                    func.params.first().cloned().unwrap_or("x".into()),
                    func.params.get(1).cloned().unwrap_or("y".into())
                );
            }
            sample_function(func, &x_grid, &y_grid, &req.x_unit, &req.y_unit, interpreter, env)?
        }
        Some(PhsValue::String(expr_str)) => sample_expression(expr_str, &x_grid, &y_grid, interpreter, env)?,
        _ => {
            return Err(PhysureError::Generic(
                "plot3d/export3d expects a function (e.g. fn P(x, y)) or expression string as first argument".into(),
            ))
        }
    };

    let clean_z = physure_core::plotting::sanitize_unit_label(if z_unit.is_empty() { "units" } else { &z_unit });
    let mesh_data = physure_core::plotting::Mesh3DData::new(
        &req.title,
        &format!("x ({})", req.x_unit),
        &format!("y ({})", req.y_unit),
        &format!("z ({})", clean_z),
        x_grid,
        y_grid,
        z_grid,
        steps,
        steps,
    );

    if name == "plot3d" {
        // Without the viewer there is still the ASCII plot; the HTML part is empty.
        #[cfg(feature = "html-viewer")]
        let html_str = mesh_data.export_html_threejs();
        #[cfg(not(feature = "html-viewer"))]
        let html_str = String::new();
        let ascii_plot = draw_3d_surface_ascii(&req.title, &req.title, interpreter)?;
        return Ok(plot_value(req.title, &req.x_unit, &req.y_unit, ascii_plot, html_str));
    }
    if !interpreter.limits.allow_files {
        return Err(PhysureError::Generic(format!("forbidden: writing '{}' is not allowed here", req.filename)));
    }
    let bytes = mesh_data.export_format(&req.format_name)?;
    std::fs::write(&req.filename, &bytes)
        .map_err(|e| PhysureError::Generic(format!("Failed to write {}: {}", req.filename, e)))?;
    Ok(Some(PhsValue::String(format!("✓ Exported 3D mesh '{}' ({})", req.filename, req.format_name))))
}

fn plot_field(args: &[PhsValue], interpreter: &PhsInterpreter, env: &std::collections::HashMap<String, PhsValue>) -> PhysureResult<Option<PhsValue>> {
    let u_expr = match args.first() {
        Some(PhsValue::String(s)) => s.as_str(),
        _ => return Err(PhysureError::Generic("plot_field expects u(x, y) expression string".into())),
    };
    let v_expr = match args.get(1) {
        Some(PhsValue::String(s)) => s.as_str(),
        _ => return Err(PhysureError::Generic("plot_field expects v(x, y) expression string".into())),
    };
    let title = match args.get(2) {
        Some(PhsValue::String(s)) => s.clone(),
        _ => format!("Vector Field Plot: F = ({}, {})", u_expr, v_expr),
    };

    let svg_plot = draw_vector_field_svg(u_expr, v_expr, &title, interpreter, env)?;
    let ascii_plot = draw_vector_field_ascii(u_expr, v_expr, &title, interpreter)?;
    Ok(plot_value(title, "x", "y", ascii_plot, svg_plot))
}

fn plot_nd(args: &[PhsValue]) -> PhysureResult<Option<PhsValue>> {
    let Some(data) = args.first() else {
        return Err(PhysureError::Generic("plot_nd expects a 2D matrix of data points".into()));
    };
    let title = match args.get(1) {
        Some(PhsValue::String(s)) => s.clone(),
        _ => "N-Dimensional Parallel Coordinates Plot".to_string(),
    };

    let (svg_plot, ascii_plot) = draw_nd_parallel_coords_svg(data, &title, args.get(2))?;
    Ok(plot_value(title, "dim", "val", ascii_plot, svg_plot))
}

fn extract_vec_f64_and_unit(val: &PhsValue) -> PhysureResult<(Vec<f64>, String, Vec<f64>)> {
    let items = match val {
        PhsValue::Vector(items) => items.as_slice(),
        _ => std::slice::from_ref(val),
    };
    let mut values = Vec::with_capacity(items.len());
    let mut errors = Vec::with_capacity(items.len());
    let mut label = String::new();
    let mut unit = None;
    for item in items {
        let (n, u) = match item {
            PhsValue::Number(n) => (*n, 0.0),
            PhsValue::Quantity(q) => {
                let target = unit.get_or_insert_with(|| q.unit.clone());
                let (n, u, name) = if q.unit == *target { q.display_parts() } else { q.convert_to(target)?.display_parts() };
                label = name;
                (n, u)
            }
            _ => return Err(PhysureError::Generic("plot requires numeric coordinates".into())),
        };
        if !n.is_finite() || !u.is_finite() {
            return Err(PhysureError::Generic("plot requires finite coordinates".into()));
        }
        values.push(n);
        errors.push(u);
    }
    Ok((values, label, errors))
}

/// The curve's height at `x_val`, by linear interpolation between the neighbouring points (the end values
/// outside the data). `pairs` is sorted by x and not empty.
fn linear_interpolation(pairs: &[(f64, f64)], x_val: f64) -> f64 {
    let first = pairs[0];
    let last = pairs[pairs.len() - 1];
    if pairs.len() == 1 || x_val <= first.0 {
        return first.1;
    }
    if x_val >= last.0 {
        return last.1;
    }
    for window in pairs.windows(2) {
        let (left, right) = (window[0], window[1]);
        if x_val >= left.0 && x_val <= right.0 {
            let dx = right.0 - left.0;
            return if dx.abs() > 1e-12 { left.1 + (x_val - left.0) / dx * (right.1 - left.1) } else { left.1 };
        }
    }
    first.1
}

/// One line of the ASCII plot: a full block where the curve passes `y_level`, a light one below the curve.
fn ascii_row(y_grid: &[f64], y_level: f64, y_span: f64, height: usize) -> String {
    y_grid
        .iter()
        .map(|&val| {
            let diff = (val - y_level).abs() / y_span;
            if diff < (1.0 / (2.0 * height as f64)) {
                '█'
            } else if val > y_level {
                '░'
            } else {
                ' '
            }
        })
        .collect()
}

fn draw_ascii_plot(x: &[f64], y: &[f64], title: &str, x_unit: &str, y_unit: &str) -> String {
    if x.is_empty() || y.is_empty() {
        return format!("📊 {}: [No data points]", title);
    }
    let n = x.len().min(y.len());
    let mut pairs: Vec<(f64, f64)> = x[..n].iter().zip(y[..n].iter()).map(|(&a, &b)| (a, b)).collect();
    pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    let x_min = pairs[0].0;
    let x_max = pairs.last().unwrap().0;

    let width = 46;
    let height = 8;

    let y_grid: Vec<f64> = (0..width)
        .map(|c| linear_interpolation(&pairs, x_min + (c as f64) * (x_max - x_min) / ((width - 1) as f64)))
        .collect();

    let y_min = y_grid.iter().cloned().fold(f64::INFINITY, f64::min);
    let y_max = y_grid.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let y_span = if y_max != y_min { y_max - y_min } else { 1.0 };

    let fmt_x = if x_unit.is_empty() { String::new() } else { format!(" {}", x_unit) };
    let fmt_y = if y_unit.is_empty() { String::new() } else { format!(" {}", y_unit) };

    let mut lines = Vec::new();
    lines.push(format!("  📊 {}", title));

    let top_y_str = format!("  {:.*e}{}", 3, y_max, fmt_y);
    lines.push(format!("{:>18} ┐", top_y_str.trim()));

    for r in (0..height).rev() {
        let y_level = y_min + (r as f64 / (height - 1) as f64) * y_span;
        lines.push(format!("                   │ {}", ascii_row(&y_grid, y_level, y_span, height)));
    }

    let bot_y_str = format!("  {:.*e}{}", 3, y_min, fmt_y);
    lines.push(format!("{:>18} └{}", bot_y_str.trim(), "─".repeat(width)));

    let x_min_str = format!("{:.*e}{}", 3, x_min, fmt_x);
    let x_max_str = format!("{:.*e}{}", 3, x_max, fmt_x);
    let x_min_trim = x_min_str.trim();
    let x_max_trim = x_max_str.trim();
    let pad_len = (width + 12).saturating_sub(x_min_trim.len() + x_max_trim.len()).max(1);
    lines.push(format!("                     {}{}{}", x_min_trim, " ".repeat(pad_len), x_max_trim));

    lines.join("\n")
}

fn draw_svg_plot(x: &[f64], y: &[f64], ux: &[f64], uy: &[f64], title: &str, x_unit: &str, y_unit: &str) -> String {
    let n = x.len();
    let mut pairs: Vec<_> = (0..n).map(|i| (x[i], y[i], ux[i], uy[i])).collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let x_min = pairs.iter().map(|&(x,_,u,_)| x-u).fold(f64::INFINITY,f64::min);
    let x_max = pairs.iter().map(|&(x,_,u,_)| x+u).fold(f64::NEG_INFINITY,f64::max);
    let y_min = pairs.iter().map(|&(_,y,_,u)| y-u).fold(f64::INFINITY,f64::min);
    let y_max = pairs.iter().map(|&(_,y,_,u)| y+u).fold(f64::NEG_INFINITY,f64::max);
    let uncertain = pairs.iter().any(|&(_,_,u,v)| u>0.0 || v>0.0);
    let y_span = if y_max != y_min { y_max - y_min } else { 1.0 };
    let x_span = if x_max != x_min { x_max - x_min } else { 1.0 };

    let width = 600.0;
    let height = 350.0;
    let padding_left = 80.0;
    let padding_bottom = 50.0;
    let padding_top = 40.0;
    let padding_right = 45.0;

    let plot_w = width - padding_left - padding_right;
    let plot_h = height - padding_top - padding_bottom;

    let mut markers = String::new();
    let mut points = Vec::with_capacity(n);
    // Keep the measured coordinates for inspection and export, independent of SVG rounding.
    let mut upper = Vec::new();
    let mut lower = Vec::new();
    for &(px, py, u, v) in &pairs {
        use std::fmt::Write;
        let sx = padding_left + ((px - x_min) / x_span) * plot_w;
        let sy = padding_top + (1.0 - (py - y_min) / y_span) * plot_h;
        points.push(format!("{sx:.1},{sy:.1}"));
        if uncertain {
            let dx = u / x_span * plot_w;
            let dy = v / y_span * plot_h;
            upper.push(format!("{sx:.2},{:.2}",sy-dy));
            lower.push(format!("{sx:.2},{:.2}",sy+dy));
            if n <= 200 {
                write!(markers, r##"<path stroke="#31547c" d="M{} {sy}H{}M{sx} {}V{}"/>"##,sx-dx,sx+dx,sy-dy,sy+dy).unwrap();
            }
        }
        if n <= 200 {
            write!(markers, r##"<circle cx="{sx:.1}" cy="{sy:.1}" r="3.2" fill="white" stroke="#01786e" stroke-width="1.8"><title>{px}, {py}</title></circle>"##).unwrap();
        }
    }
    let points_str = points.join(" ");
    let samples = pairs.iter().map(|(x, y, u, v)| if uncertain { format!("{x},{y},{u},{v}") } else { format!("{x},{y}") }).collect::<Vec<_>>().join(" ");
    let mut grid = String::new();
    for i in 1..4 {
        use std::fmt::Write;
        let t = i as f64 / 4.0;
        let sx = padding_left + t * plot_w;
        let sy = padding_top + (1.0 - t) * plot_h;
        if x_min != x_max {
            write!(grid, r##"<path d="M{sx} {padding_top}v{plot_h}" stroke="#dce6ea"/><text x="{sx}" y="320" text-anchor="middle">{}</text>"##, tick(x_min + t * x_span)).unwrap();
        }
        if y_min != y_max {
            write!(grid, r##"<path d="M{padding_left} {sy}h{plot_w}" stroke="#dce6ea"/><text x="72" y="{sy}" text-anchor="end">{}</text>"##, tick(y_min + t * y_span)).unwrap();
        }
    }

    let fill_first = format!("{:.1},{:.1}", padding_left, padding_top + plot_h);
    let fill_last = format!("{:.1},{:.1}", padding_left + plot_w, padding_top + plot_h);
    let fill_points = if uncertain {
        upper.extend(lower.into_iter().rev());
        upper.join(" ")
    } else { format!("{fill_first} {points_str} {fill_last}") };
    let legend = if uncertain { r##"<text x="555" y="35" text-anchor="end" font-size="10" fill="#31547c">±1 u</text>"## } else { "" };

    let x_label = if x_unit.is_empty() { "x".to_string() } else { format!("x ({})", x_unit) };
    let y_label = if y_unit.is_empty() { "y".to_string() } else { format!("y ({})", y_unit) };

    format!(
        r###"<svg xmlns="http://www.w3.org/2000/svg" class="curve" data-points="{samples}" data-x="{x_label}" data-y="{y_label}" viewBox="0 0 {w} {h}" width="{w}" height="{h}" style="background-color:#f5f9fa; font-family:sans-serif;"><rect width="100%" height="100%" fill="#f5f9fa"/><text x="{title_x}" y="25" fill="#19364b" font-size="14" font-weight="bold" text-anchor="middle">{title}</text><rect x="{pl}" y="{pt}" width="{pw}" height="{ph}" fill="#ffffff" stroke="#bacdd4" stroke-width="1"/><g fill="#354e62" font-size="10">{grid}</g>{legend}<polygon points="{fill_points}" fill="#01786e" fill-opacity="0.15"/><polyline points="{points_str}" fill="none" stroke="#01786e" stroke-width="2.5" stroke-linecap="round"/>{markers}<text x="{pl}" y="{y_max_y}" fill="#354e62" font-size="10" text-anchor="end" dx="-8">{y_max}</text><text x="{pl}" y="{y_min_y}" fill="#354e62" font-size="10" text-anchor="end" dx="-8">{y_min}</text><text x="{pl}" y="{x_min_y}" fill="#354e62" font-size="10" text-anchor="middle">{x_min}</text><text x="{x_max_x}" y="{x_min_y}" fill="#354e62" font-size="10" text-anchor="middle">{x_max}</text><text x="{title_x}" y="{x_lbl_y}" fill="#354e62" font-size="11" text-anchor="middle">{x_label}</text><text x="15" y="{y_lbl_y}" fill="#354e62" font-size="11" text-anchor="middle" transform="rotate(-90 15 {y_lbl_y})">{y_label}</text></svg>"###,
        w = width, h = height,
        title_x = width / 2.0,
        title = svg_text(title),
        pl = padding_left, pt = padding_top, pw = plot_w, ph = plot_h,
        fill_points = fill_points,
        points_str = points_str,
        y_max_y = padding_top + 12.0,
        y_min_y = padding_top + plot_h,
        x_min_y = padding_top + plot_h + 20.0,
        x_max_x = padding_left + plot_w,
        x_lbl_y = padding_top + plot_h + 38.0,
        y_lbl_y = padding_top + plot_h / 2.0,
        x_min = tick(x_min), x_max = tick(x_max), y_min = tick(y_min), y_max = tick(y_max),
        x_label = svg_text(&x_label), y_label = svg_text(&y_label)
    )
}



fn draw_3d_surface_ascii(_expr_str: &str, title: &str, _interpreter: &PhsInterpreter) -> PhysureResult<String> {
    Ok(format!("🏔️ {} [3D Surface View]", title))
}

fn draw_vector_field_svg(
    u_expr: &str,
    v_expr: &str,
    title: &str,
    interpreter: &PhsInterpreter,
    env: &std::collections::HashMap<String, PhsValue>,
) -> PhysureResult<String> {
    let parse_expr = |s: &str| -> PhysureResult<crate::ast::Expr> {
        let inlined = preprocess_symbolic_expression(s, interpreter, env)?;
        let program = crate::parser::parse_phs(&inlined)?;
        match program.statements.first() {
            Some(crate::ast::Statement::Expr(e)) => Ok(e.clone()),
            Some(crate::ast::Statement::Assignment(node)) => Ok(node.value.clone()),
            _ => Err(PhysureError::Generic("Failed to parse field expression".into())),
        }
    };
    let u_ast = parse_expr(u_expr)?;
    let v_ast = parse_expr(v_expr)?;

    let grid_size = 12;
    let plot_w = 480.0;
    let plot_h = 300.0;
    let padding_left = 60.0;
    let padding_top = 50.0;

    let mut arrows = Vec::new();
    let mut vectors = Vec::new();

    for i in 0..grid_size {
        let gx = -2.0 + (i as f64) * 4.0 / ((grid_size - 1) as f64);
        let sx = padding_left + (i as f64) * plot_w / ((grid_size - 1) as f64);
        for j in 0..grid_size {
            let gy = -2.0 + (j as f64) * 4.0 / ((grid_size - 1) as f64);
            let sy = padding_top + (1.0 - (j as f64) / ((grid_size - 1) as f64)) * plot_h;

            let mut env = interpreter.env.clone();
            env.insert("x".to_string(), PhsValue::Number(gx));
            env.insert("y".to_string(), PhsValue::Number(gy));

            let u = match interpreter.eval_expr(&u_ast, &env) { Ok(PhsValue::Number(n)) => n, Ok(PhsValue::Quantity(q)) => q.value.mean(), _ => 0.0 };
            let v = match interpreter.eval_expr(&v_ast, &env) { Ok(PhsValue::Number(n)) => n, Ok(PhsValue::Quantity(q)) => q.value.mean(), _ => 0.0 };

            vectors.push(format!("{gx},{gy},{u},{v}"));
            let len = (u * u + v * v).sqrt();
            let scale = if len > 1e-6 { (15.0 / len).min(18.0) } else { 0.0 };
            let ex = sx + u * scale;
            let ey = sy - v * scale;

            let hue = (240.0 - (len / 5.0).min(1.0) * 240.0).clamp(0.0, 240.0);

            arrows.push(format!(
                "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"hsl({:.0},80%,60%)\" stroke-width=\"2\" marker-end=\"url(#arrow)\"/>",
                sx, sy, ex, ey, hue
            ));
        }
    }

    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 600 400\" width=\"100%\" height=\"100%\" data-field=\"{}\"><defs><marker id=\"arrow\" viewBox=\"0 0 10 10\" refX=\"5\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 0 L 10 5 L 0 10 z\" fill=\"#58a6ff\"/></marker></defs><rect width=\"100%\" height=\"100%\" fill=\"#0d1117\"/><text x=\"300\" y=\"30\" text-anchor=\"middle\" fill=\"#58a6ff\" font-family=\"sans-serif\" font-size=\"16\" font-weight=\"bold\">{}</text>{}</svg>",
        vectors.join(" "), svg_text(title), arrows.join("\n")
    ))
}

fn draw_vector_field_ascii(_u_expr: &str, _v_expr: &str, title: &str, _interpreter: &PhsInterpreter) -> PhysureResult<String> {
    Ok(format!("↗️ {} [Vector Field View]", title))
}

fn svg_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn tick(value: f64) -> String {
    if value != 0.0 && !(0.001..10000.0).contains(&value.abs()) {
        format!("{value:.3e}")
    } else {
        format!("{value:.3}").trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// Rows are samples. Each column has an independent scale in the first sample's unit.
fn draw_nd_parallel_coords_svg(
    val: &PhsValue,
    title: &str,
    labels: Option<&PhsValue>,
) -> PhysureResult<(String, String)> {
    use physure_core::units::RationalUnit;
    use std::fmt::Write;
    let error = |reason: &str| PhysureError::Generic(format!("plot_nd {reason}"));
    let PhsValue::Vector(rows) = val else {
        return Err(error("expects a 2D matrix of data points"));
    };
    let Some(PhsValue::Vector(first)) = rows.first() else {
        return Err(error("expects a non-empty 2D matrix of data points"));
    };
    let dims = first.len();
    if dims < 2 {
        return Err(error("requires at least two dimensions"));
    }
    let units: Vec<_> = first.iter().map(|v| match v {
        PhsValue::Quantity(q) => q.unit.clone(),
        _ => RationalUnit::dimensionless(),
    }).collect();
    let mut names = Vec::new();
    for (i, unit) in units.iter().enumerate() {
        let mut name = match labels {
            None => format!("D{}", i + 1),
            Some(PhsValue::Vector(items)) if items.len() == dims => match &items[i] {
                PhsValue::String(text) if !text.trim().is_empty() => text.clone(),
                _ => return Err(error("requires non-empty text for each axis label")),
            },
            _ => return Err(error("expects one label per dimension")),
        };
        if !unit.dimensions.is_empty() {
            name.push_str(&format!(" ({})", unit.__repr__()));
        }
        names.push(svg_text(&name));
    }
    let mut bounds = vec![(f64::INFINITY, f64::NEG_INFINITY); dims];
    let mut matrix = Vec::new();
    for (index, sample) in rows.iter().enumerate() {
        let PhsValue::Vector(cols) = sample else {
            return Err(error("expects a 2D matrix of data points"));
        };
        if cols.len() != dims {
            return Err(error(&format!("row {} has {} values, expected {dims}", index + 1, cols.len())));
        }
        let mut row = Vec::with_capacity(dims);
        for (i, item) in cols.iter().enumerate() {
            let value = match item {
                PhsValue::Number(n) if units[i].dimensions.is_empty() => *n,
                PhsValue::Quantity(q) if q.unit == units[i] => q.value.mean(),
                PhsValue::Quantity(q) => q.convert_to(&units[i])?.value.mean(),
                _ => return Err(error("requires numeric values with compatible units per column")),
            };
            if !value.is_finite() {
                return Err(error("requires finite values"));
            }
            bounds[i].0 = bounds[i].0.min(value);
            bounds[i].1 = bounds[i].1.max(value);
            row.push(value);
        }
        matrix.push(row);
    }

    let width = (dims * 116).max(580);
    let x = |i: usize| 58.0 + i as f64 * (width - 116) as f64 / (dims - 1) as f64;
    let mut svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" class="parallel" viewBox="0 0 {width} 352" width="{width}" height="352" role="img" font-family="system-ui,sans-serif" font-size="12" text-anchor="middle" fill="#19364b"><title>{}</title><rect width="100%" height="100%" fill="#f5f9fa"/>"##, svg_text(title));
    for y in [68, 124, 180, 236, 292] {
        write!(svg, r##"<path d="M58 {y} H{}" stroke="#d6e2e6" stroke-dasharray="4 4"/>"##, width - 58).unwrap();
    }
    for (i, &(min, max)) in bounds.iter().enumerate() {
        let pos = x(i);
        let name = &names[i];
        let fit = if name.chars().count() > 14 { r#" textLength="106" lengthAdjust="spacingAndGlyphs""# } else { "" };
        write!(svg, r##"<g transform="translate({pos} 0)"><text y="25" font-weight="600"{fit}>{name}</text><path d="M0 68V292" stroke="#92aab5"/>"##).unwrap();
        if min == max {
            write!(svg, r#"<text y="54">= {}</text>"#, tick(min)).unwrap();
        } else {
            write!(svg, r#"<text y="54">{}</text><text y="317">{}</text>"#, tick(max), tick(min)).unwrap();
        }
        svg.push_str("</g>");
    }
    let palette = ["#01786e", "#b15010", "#3454bb", "#933981", "#507410", "#a73147"];
    for (index, row) in matrix.iter().enumerate() {
        let mut points = Vec::new();
        let mut dots = String::new();
        for (i, &v) in row.iter().enumerate() {
            let (min, max) = bounds[i];
            let fraction = if min == max {
                0.5
            } else if (max - min).is_infinite() {
                (v / 2.0 - min / 2.0) / (max / 2.0 - min / 2.0)
            } else {
                (v - min) / (max - min)
            };
            let (px, py) = (x(i), 292.0 - 224.0 * fraction);
            points.push(format!("{px:.2},{py:.2}"));
            write!(dots, r#"<circle cx="{px:.2}" cy="{py:.2}" r="3.6" data-value="{v}"><title>#{} · {} = {v}</title></circle>"#, index + 1, names[i]).unwrap();
        }
        let color = palette[index % palette.len()];
        write!(svg, r#"<g class="sample" fill="{color}"><polyline points="{}" stroke="{color}" fill="none" stroke-width="2.4" stroke-linejoin="round"/>{dots}</g>"#, points.join(" ")).unwrap();
    }
    svg.push_str("</svg>");
    let ascii = format!("{title} [N-D Parallel Coordinates: {dims} dimensions, {} samples]", rows.len());
    Ok((svg, ascii))
}
