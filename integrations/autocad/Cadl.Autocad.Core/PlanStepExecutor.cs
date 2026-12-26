// Licensed under the Apache License, Version 2.0.
// Pure AcDbMgd/AcCoreMgd deterministic plan-step executor for headless accoreconsole.exe qualification.
// Contains ZERO planning, motif mining, coaching, or AI logic.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using Autodesk.AutoCAD.Colors;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;

namespace Cadl.Autocad.Core;

public sealed class PlanStepExecutionResult
{
    public string StepDeltasFile { get; init; } = "step_deltas.jsonl";
    public List<string> Diagnostics { get; init; } = [];
}

public static class PlanStepExecutor
{
    public static PlanStepExecutionResult Execute(
        Database db,
        string jobDir,
        IReadOnlyList<PlanCommandStepDto> steps,
        string outputDxfPath)
    {
        if (steps.Count == 0)
        {
            throw new InvalidOperationException("execute_plan_steps requires at least one step.");
        }

        string deltasFile = "step_deltas.jsonl";
        string deltasPath = Path.Combine(jobDir, deltasFile);
        var stepHandles = new Dictionary<string, List<ObjectId>>(StringComparer.Ordinal);
        var diagnostics = new List<string>();
        Matrix3d activeUcs = Matrix3d.Identity;
        double activeUcsAngleDeg = 0.0;

        foreach (PlanCommandStepDto step in steps)
        {
            var created = new List<string>();
            var modified = new List<string>();
            var erased = new List<string>();
            var createdIds = new List<ObjectId>();
            string cmd = NormalizeCmd(step.GlobalCommand);
            Dictionary<string, string> kv = ParseKv(step.Inputs);

            try
            {
                switch (cmd)
                {
                    case "UCS":
                    {
                        string mode = GetOr(kv, "mode", "world").ToLowerInvariant();
                        if (mode == "world")
                        {
                            activeUcs = Matrix3d.Identity;
                            activeUcsAngleDeg = 0.0;
                        }
                        else
                        {
                            Point2d orig = ParsePt2(GetReq(kv, "origin", step.StepId));
                            double ang = ParseDouble(GetOr(kv, "angle_deg", "0"));
                            double rad = ang * Math.PI / 180.0;
                            activeUcs = Matrix3d.Displacement(new Vector3d(orig.X, orig.Y, 0.0))
                                * Matrix3d.Rotation(rad, Vector3d.ZAxis, Point3d.Origin);
                            activeUcsAngleDeg = ang;
                        }
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "LAYER":
                    {
                        string layerName = GetReq(kv, "name", step.StepId);
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layerName);
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "LINE":
                    {
                        Point2d p1 = ParsePt2(GetReq(kv, "start", step.StepId));
                        Point2d p2 = ParsePt2(GetReq(kv, "end", step.StepId));
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var line = new Line(ToWcs(p1, activeUcs), ToWcs(p2, activeUcs)) { Layer = layer };
                        ObjectId id = ms.AppendEntity(line);
                        tr.AddNewlyCreatedDBObject(line, true);
                        createdIds.Add(id);
                        created.Add(id.Handle.ToString().ToUpperInvariant());
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "RECTANG":
                    {
                        Point2d c0 = ParsePt2(GetReq(kv, "corner0", step.StepId));
                        Point2d c1 = ParsePt2(GetReq(kv, "corner1", step.StepId));
                        string layer = GetOr(kv, "layer", "0");
                        double minX = Math.Min(c0.X, c1.X);
                        double minY = Math.Min(c0.Y, c1.Y);
                        double maxX = Math.Max(c0.X, c1.X);
                        double maxY = Math.Max(c0.Y, c1.Y);
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var pl = new Polyline { Layer = layer, Closed = true };
                        Point2d[] pts = [new(minX, minY), new(maxX, minY), new(maxX, maxY), new(minX, maxY)];
                        for (int i = 0; i < 4; i++)
                        {
                            Point3d w = ToWcs(pts[i], activeUcs);
                            pl.AddVertexAt(i, new Point2d(w.X, w.Y), 0.0, 0.0, 0.0);
                        }
                        ObjectId id = ms.AppendEntity(pl);
                        tr.AddNewlyCreatedDBObject(pl, true);
                        createdIds.Add(id);
                        created.Add(id.Handle.ToString().ToUpperInvariant());
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "PLINE":
                    {
                        string layer = GetOr(kv, "layer", "0");
                        bool closed = bool.Parse(GetOr(kv, "closed", "false"));
                        string rawVerts = GetReq(kv, "vertices", step.StepId);
                        string[] parts = rawVerts.Split(';', StringSplitOptions.RemoveEmptyEntries);
                        if (parts.Length < 2)
                        {
                            throw new InvalidOperationException($"PLINE step '{step.StepId}' needs >= 2 vertices.");
                        }
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var pl = new Polyline { Layer = layer, Closed = closed };
                        for (int i = 0; i < parts.Length; i++)
                        {
                            string[] fields = parts[i].Split(',');
                            if (fields.Length < 2)
                            {
                                throw new InvalidOperationException($"Invalid vertex '{parts[i]}' in step '{step.StepId}'.");
                            }
                            double vx = ParseDouble(fields[0]);
                            double vy = ParseDouble(fields[1]);
                            double bulge = fields.Length >= 3 ? ParseDouble(fields[2]) : 0.0;
                            Point3d w = ToWcs(new Point2d(vx, vy), activeUcs);
                            pl.AddVertexAt(i, new Point2d(w.X, w.Y), bulge, 0.0, 0.0);
                        }
                        ObjectId id = ms.AppendEntity(pl);
                        tr.AddNewlyCreatedDBObject(pl, true);
                        createdIds.Add(id);
                        created.Add(id.Handle.ToString().ToUpperInvariant());
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "CIRCLE":
                    {
                        Point2d center = ParsePt2(GetReq(kv, "center", step.StepId));
                        double radius = ParseDouble(GetReq(kv, "radius", step.StepId));
                        if (radius <= 0.0 || !double.IsFinite(radius))
                        {
                            throw new InvalidOperationException($"Invalid CIRCLE radius {radius} in step '{step.StepId}'.");
                        }
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var c = new Circle(ToWcs(center, activeUcs), Vector3d.ZAxis, radius) { Layer = layer };
                        ObjectId id = ms.AppendEntity(c);
                        tr.AddNewlyCreatedDBObject(c, true);
                        createdIds.Add(id);
                        created.Add(id.Handle.ToString().ToUpperInvariant());
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "ARC":
                    {
                        Point2d center = ParsePt2(GetReq(kv, "center", step.StepId));
                        double radius = ParseDouble(GetReq(kv, "radius", step.StepId));
                        if (radius <= 0.0 || !double.IsFinite(radius))
                        {
                            throw new InvalidOperationException($"Invalid ARC radius {radius} in step '{step.StepId}'.");
                        }
                        double sDeg = ParseDouble(GetReq(kv, "start_deg", step.StepId)) + activeUcsAngleDeg;
                        double eDeg = ParseDouble(GetReq(kv, "end_deg", step.StepId)) + activeUcsAngleDeg;
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var arc = new Arc(
                            ToWcs(center, activeUcs),
                            Vector3d.ZAxis,
                            radius,
                            sDeg * Math.PI / 180.0,
                            eDeg * Math.PI / 180.0)
                        {
                            Layer = layer,
                        };
                        ObjectId id = ms.AppendEntity(arc);
                        tr.AddNewlyCreatedDBObject(arc, true);
                        createdIds.Add(id);
                        created.Add(id.Handle.ToString().ToUpperInvariant());
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "FILLET":
                    {
                        double radius = ParseDouble(GetReq(kv, "radius", step.StepId));
                        string targetRef = GetReq(kv, "target", step.StepId);
                        if (!stepHandles.TryGetValue(targetRef, out List<ObjectId>? targets) || targets.Count == 0)
                        {
                            throw new InvalidOperationException(
                                $"FILLET step '{step.StepId}' references missing/unexecuted target step '{targetRef}'.");
                        }
                        if (radius <= 0.0 || !double.IsFinite(radius))
                        {
                            throw new InvalidOperationException($"FILLET radius must be > 0 (got {radius}).");
                        }
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        if (tr.GetObject(targets[0], OpenMode.ForWrite) is not Polyline pl
                            || !pl.Closed
                            || pl.NumberOfVertices != 4)
                        {
                            throw new InvalidOperationException(
                                $"FILLET polyline mode requires a closed 4-vertex polyline target ('{targetRef}').");
                        }
                        List<(Point2d Pt, double Bulge)> rounded = ComputeFilletedRect(pl, radius);
                        int origCount = pl.NumberOfVertices;
                        for (int i = 0; i < rounded.Count; i++)
                        {
                            pl.AddVertexAt(origCount + i, rounded[i].Pt, rounded[i].Bulge, 0.0, 0.0);
                        }
                        for (int i = 0; i < origCount; i++)
                        {
                            pl.RemoveVertexAt(0);
                        }
                        pl.Closed = true;
                        modified.Add(pl.Handle.ToString().ToUpperInvariant());
                        createdIds.Add(pl.ObjectId);
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "ARRAYPOLAR":
                    {
                        string srcRef = GetReq(kv, "source", step.StepId);
                        if (!stepHandles.TryGetValue(srcRef, out List<ObjectId>? seeds) || seeds.Count == 0)
                        {
                            throw new InvalidOperationException(
                                $"ARRAYPOLAR step '{step.StepId}' references missing source step '{srcRef}'.");
                        }
                        Point2d center = ParsePt2(GetReq(kv, "center", step.StepId));
                        int count = int.Parse(GetReq(kv, "count", step.StepId), CultureInfo.InvariantCulture);
                        double stepDeg = ParseDouble(GetReq(kv, "step_deg", step.StepId));
                        if (count < 2 || count > 1000)
                        {
                            throw new InvalidOperationException($"ARRAYPOLAR count must be between 2 and 1000 (got {count}).");
                        }
                        Point3d wcsCenter = ToWcs(center, activeUcs);
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        var ms = OpenModelSpace(tr, db);
                        createdIds.AddRange(seeds);
                        for (int k = 1; k < count; k++)
                        {
                            double rad = (stepDeg * k) * Math.PI / 180.0;
                            Matrix3d rot = Matrix3d.Rotation(rad, Vector3d.ZAxis, wcsCenter);
                            foreach (ObjectId sid in seeds)
                            {
                                var seedEnt = (Entity)tr.GetObject(sid, OpenMode.ForRead);
                                var clone = (Entity)seedEnt.Clone();
                                clone.TransformBy(rot);
                                ObjectId cid = ms.AppendEntity(clone);
                                tr.AddNewlyCreatedDBObject(clone, true);
                                createdIds.Add(cid);
                                created.Add(cid.Handle.ToString().ToUpperInvariant());
                            }
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "HATCH":
                    {
                        string boundaryRef = GetReq(kv, "boundary", step.StepId);
                        if (!stepHandles.TryGetValue(boundaryRef, out List<ObjectId>? boundaryIds) || boundaryIds.Count == 0)
                        {
                            throw new InvalidOperationException(
                                $"HATCH step '{step.StepId}' depends on missing/unexecuted boundary step '{boundaryRef}'.");
                        }
                        string pattern = GetOr(kv, "pattern", "ANSI31");
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var hatch = new Hatch { Layer = layer };
                        ObjectId hid = ms.AppendEntity(hatch);
                        tr.AddNewlyCreatedDBObject(hatch, true);
                        hatch.SetHatchPattern(HatchPatternType.PreDefined, pattern);
                        hatch.Associative = false;
                        var ids = new ObjectIdCollection();
                        foreach (ObjectId bid in boundaryIds)
                        {
                            ids.Add(bid);
                        }
                        hatch.AppendLoop(HatchLoopTypes.Default, ids);
                        hatch.EvaluateHatch(true);
                        createdIds.Add(hid);
                        created.Add(hid.Handle.ToString().ToUpperInvariant());
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "DIMLINEAR":
                    {
                        string? anchorRef = kv.GetValueOrDefault("anchor");
                        if (!string.IsNullOrEmpty(anchorRef) && !stepHandles.ContainsKey(anchorRef))
                        {
                            throw new InvalidOperationException(
                                $"DIMLINEAR step '{step.StepId}' depends on missing/unexecuted anchor step '{anchorRef}'.");
                        }
                        Point2d p1 = ParsePt2(GetReq(kv, "p1", step.StepId));
                        Point2d p2 = ParsePt2(GetReq(kv, "p2", step.StepId));
                        Point2d dimPt = kv.TryGetValue("dim_line", out string? dp)
                            ? ParsePt2(dp)
                            : new Point2d(p2.X, Math.Min(p1.Y, p2.Y) - 15.0);
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var dim = new RotatedDimension(
                            activeUcsAngleDeg * Math.PI / 180.0,
                            ToWcs(p1, activeUcs),
                            ToWcs(p2, activeUcs),
                            ToWcs(dimPt, activeUcs),
                            string.Empty,
                            db.Dimstyle)
                        {
                            Layer = layer,
                        };
                        ObjectId did = ms.AppendEntity(dim);
                        tr.AddNewlyCreatedDBObject(dim, true);
                        createdIds.Add(did);
                        created.Add(did.Handle.ToString().ToUpperInvariant());
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    default:
                        throw new NotSupportedException(
                            $"Unsupported execute_plan_steps command '{cmd}' in step '{step.StepId}'.");
                }

                AtomicProtocol.AppendJsonLineSynced(deltasPath, new
                {
                    schema = "cadl.bridge.step_delta",
                    schema_version = "1.0.0",
                    step_id = step.StepId,
                    global_command = cmd,
                    status = "ok",
                    created_handles = created,
                    modified_handles = modified,
                    erased_handles = erased,
                });
            }
            catch (Exception ex)
            {
                AtomicProtocol.AppendJsonLineSynced(deltasPath, new
                {
                    schema = "cadl.bridge.step_delta",
                    schema_version = "1.0.0",
                    step_id = step.StepId,
                    global_command = cmd,
                    status = "failed",
                    created_handles = created,
                    modified_handles = modified,
                    erased_handles = erased,
                    error = ex.Message,
                });
                throw;
            }
        }

        db.DxfOut(outputDxfPath, 16, DwgVersion.AC1032);
        diagnostics.Add($"Executed {steps.Count} step(s) and exported AC1032 DXF.");
        return new PlanStepExecutionResult
        {
            StepDeltasFile = deltasFile,
            Diagnostics = diagnostics,
        };
    }

    private static List<(Point2d Pt, double Bulge)> ComputeFilletedRect(Polyline pl, double r)
    {
        var verts = new Point2d[4];
        for (int i = 0; i < 4; i++)
        {
            verts[i] = pl.GetPoint2dAt(i);
        }
        var result = new List<(Point2d Pt, double Bulge)>(8);
        for (int i = 0; i < 4; i++)
        {
            Point2d prev = verts[(i + 3) % 4];
            Point2d curr = verts[i];
            Point2d next = verts[(i + 1) % 4];
            Vector2d vIn = curr - prev;
            Vector2d vOut = next - curr;
            double lenIn = vIn.Length;
            double lenOut = vOut.Length;
            if (lenIn <= 2.0 * r + 1e-9 || lenOut <= 2.0 * r + 1e-9)
            {
                throw new InvalidOperationException(
                    $"FILLET radius {r} too large for rectangle edge lengths ({lenIn:F2}, {lenOut:F2}).");
            }
            Vector2d uIn = vIn / lenIn;
            Vector2d uOut = vOut / lenOut;
            double dot = uIn.X * uOut.X + uIn.Y * uOut.Y;
            if (Math.Abs(dot) > 1e-4)
            {
                throw new InvalidOperationException(
                    $"FILLET polyline rectangle mode requires perpendicular corners (|dot|={Math.Abs(dot):F4}).");
            }
            double cross = uIn.X * uOut.Y - uIn.Y * uOut.X;
            double bulge = cross >= 0.0 ? Math.Tan(Math.PI / 8.0) : -Math.Tan(Math.PI / 8.0);
            result.Add((curr - uIn * r, bulge));
            result.Add((curr + uOut * r, 0.0));
        }
        return result;
    }

    private static BlockTableRecord OpenModelSpace(Transaction tr, Database db)
    {
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        return (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);
    }

    private static void EnsureLayer(Transaction tr, Database db, string layerName)
    {
        if (string.IsNullOrWhiteSpace(layerName) || string.Equals(layerName, "0", StringComparison.OrdinalIgnoreCase))
        {
            return;
        }
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        if (lt.Has(layerName))
        {
            return;
        }
        lt.UpgradeOpen();
        var rec = new LayerTableRecord
        {
            Name = layerName,
            Color = Color.FromColorIndex(ColorMethod.ByAci, 7),
        };
        lt.Add(rec);
        tr.AddNewlyCreatedDBObject(rec, true);
    }

    private static Point3d ToWcs(Point2d p, Matrix3d ucs) => new Point3d(p.X, p.Y, 0.0).TransformBy(ucs);

    private static string NormalizeCmd(string raw) =>
        raw.Trim().TrimStart('_', '.', '-').ToUpperInvariant();

    private static Dictionary<string, string> ParseKv(IReadOnlyList<string> inputs)
    {
        var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (string item in inputs)
        {
            int eq = item.IndexOf('=');
            if (eq > 0)
            {
                map[item[..eq].Trim()] = item[(eq + 1)..].Trim();
            }
        }
        return map;
    }

    private static string GetReq(Dictionary<string, string> kv, string key, string stepId) =>
        kv.TryGetValue(key, out string? v) && !string.IsNullOrWhiteSpace(v)
            ? v
            : throw new InvalidOperationException($"Missing required '{key}=...' input on step '{stepId}'.");

    private static string GetOr(Dictionary<string, string> kv, string key, string fallback) =>
        kv.TryGetValue(key, out string? v) && !string.IsNullOrWhiteSpace(v) ? v : fallback;

    private static Point2d ParsePt2(string raw)
    {
        string[] parts = raw.Split(',');
        if (parts.Length < 2)
        {
            throw new InvalidOperationException($"Invalid 2D point '{raw}'.");
        }
        return new Point2d(ParseDouble(parts[0]), ParseDouble(parts[1]));
    }

    private static double ParseDouble(string raw)
    {
        double value = double.Parse(raw.Trim(), NumberStyles.Float, CultureInfo.InvariantCulture);
        if (!double.IsFinite(value))
        {
            throw new InvalidOperationException($"Non-finite numeric value '{raw}'.");
        }
        return value;
    }
}
