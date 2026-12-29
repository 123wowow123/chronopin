// Match the map's Douglas-Peucker simplification. The working stack avoids
// recursive calls even on perimeters containing hundreds of thousands of points.
use serde_json::{Value, json};
use std::collections::HashSet;

type Point = [f64; 2];
type Ring = Vec<Point>;
type Polygon = Vec<Ring>;

fn simplify_ring(ring: &Ring, tolerance: f64) -> Ring {
    if ring.len() < 4 {
        return vec![];
    }
    let mut keep = vec![false; ring.len()];
    keep[0] = true;
    keep[ring.len() - 1] = true;
    let mut stack = vec![(0, ring.len() - 1)];
    while let Some((start, end)) = stack.pop() {
        let [x, y] = ring[start];
        let dx = ring[end][0] - x;
        let dy = ring[end][1] - y;
        let span = dx * dx + dy * dy;
        let mut max = tolerance * tolerance;
        let mut far = None;
        for (i, &[a, b]) in ring.iter().enumerate().take(end).skip(start + 1) {
            let px = a - x;
            let py = b - y;
            let t = if span == 0. {
                0.
            } else {
                ((px * dx + py * dy) / span).clamp(0., 1.)
            };
            let distance = (px - t * dx).powi(2) + (py - t * dy).powi(2);
            if distance > max {
                max = distance;
                far = Some(i)
            }
        }
        if let Some(i) = far {
            keep[i] = true;
            stack.push((start, i));
            stack.push((i, end));
        }
    }
    ring.iter()
        .zip(keep)
        .filter_map(|(&p, k)| k.then_some(p))
        .collect()
}

fn draw(polygons: &[Polygon], tolerance: f64) -> Vec<Polygon> {
    let mut result = polygons
        .iter()
        .map(|p| {
            p.iter()
                .map(|r| simplify_ring(r, tolerance))
                .filter(|r| r.len() >= 4)
                .collect::<Polygon>()
        })
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>();
    if result.is_empty() {
        let mut x0 = f64::INFINITY;
        let mut y0 = f64::INFINITY;
        let mut x1 = f64::NEG_INFINITY;
        let mut y1 = f64::NEG_INFINITY;
        for [x, y] in polygons.iter().flatten().flatten().copied() {
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        if x0.is_finite() {
            result.push(vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]]);
        }
    }
    for v in result.iter_mut().flatten().flatten().flatten() {
        *v = (*v * 1e5 + 0.5).floor() / 1e5;
    }
    result
}

fn count(v: &Value) -> usize {
    if let Some(list) = v.as_array() {
        if list.first().is_some_and(Value::is_number) {
            return 1;
        }
        list.iter().map(count).sum()
    } else {
        0
    }
}

pub(crate) fn features(items: &mut Value, budget: usize, credits: bool) {
    let Some(list) = items.as_array_mut() else {
        return;
    };
    if credits && list.len() >= 50 {
        let mut seen = HashSet::new();
        for f in list.iter_mut() {
            let kind = &f["properties"]["kind"];
            if matches!(kind.as_str(), Some("wildfire" | "flood" | "district"))
                && !seen.insert(f["properties"].to_string())
            {
                f["properties"] = json!({"kind":kind});
            }
        }
    }
    if list
        .iter()
        .map(|f| count(&f["geometry"]["coordinates"]))
        .sum::<usize>()
        <= budget
    {
        return;
    }
    let mut fixed = 0;
    let mut shapes = Vec::new();
    for (i, f) in list.iter().enumerate() {
        let geom = &f["geometry"];
        let coords = &geom["coordinates"];
        let single = geom["type"] == "Polygon";
        let polygons = if single {
            serde_json::from_value::<Polygon>(coords.clone())
                .ok()
                .map(|p| vec![p])
        } else if geom["type"] == "MultiPolygon" {
            serde_json::from_value::<Vec<Polygon>>(coords.clone()).ok()
        } else {
            None
        };
        if let Some(p) = polygons {
            shapes.push((i, single, p))
        } else {
            fixed += count(coords)
        }
    }
    let mut tolerance = 0.0002;
    while tolerance <= 0.05 {
        let mut size = fixed;
        for (i, single, polygons) in &shapes {
            let visible = draw(polygons, tolerance);
            size += visible.iter().flatten().map(Vec::len).sum::<usize>();
            list[*i]["geometry"]["coordinates"] = if *single {
                json!(visible.first().cloned().unwrap_or_default())
            } else {
                json!(visible)
            };
        }
        if size <= budget {
            break;
        }
        tolerance *= 2.;
    }
}

pub(super) fn simplify(mut row: Value) -> Value {
    let geo = &mut row["geojson"];
    features(&mut geo["features"], 60_000, true);
    if let Some(redraws) = geo.get_mut("districtRedraws").and_then(Value::as_array_mut) {
        for redraw in redraws {
            for plan in ["before", "after"] {
                features(&mut redraw[plan]["features"], 15_000, false)
            }
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removes_collinear_points_but_preserves_closure() {
        let ring = vec![[0., 0.], [0., 1.], [0., 2.], [2., 2.], [2., 0.], [0., 0.]];
        let simplified = simplify_ring(&ring, 0.001);
        assert_eq!(simplified.len(), 5);
        assert_eq!(simplified.first(), simplified.last());
    }
    #[test]
    fn collapsed_geometry_becomes_box() {
        let result = draw(
            &[vec![vec![
                [1., 1.],
                [1., 1.00001],
                [1.00001, 1.00001],
                [1., 1.],
            ]]],
            0.01,
        );
        assert_eq!(result[0][0].len(), 5);
    }
}
