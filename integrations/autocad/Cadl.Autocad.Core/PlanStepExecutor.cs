// Licensed under the Apache License, Version 2.0.
// Pure AcDbMgd/AcCoreMgd deterministic plan-step executor for headless accoreconsole.exe execution.
// Contains ZERO planning, motif mining, coaching, or AI logic.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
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
    private const int MaxArrayItems = 1000;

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
                        short? colorAci = kv.TryGetValue("color_aci", out string? cRaw)
                            ? ParseShort(cRaw, "color_aci", step.StepId)
                            : null;
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layerName, colorAci);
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
                        created.Add(HandleHex(id));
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
                        created.Add(HandleHex(id));
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "PLINE":
                    {
                        string layer = GetOr(kv, "layer", "0");
                        bool closed = ParseBool(GetOr(kv, "closed", "false"), "closed", step.StepId);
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
                        created.Add(HandleHex(id));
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
                        created.Add(HandleHex(id));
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
                        created.Add(HandleHex(id));
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "OFFSET":
                    {
                        List<ObjectId> sources = ResolveStepRefs(stepHandles, GetReq(kv, "source", step.StepId), step.StepId, "OFFSET");
                        double distance = ParseDouble(GetReq(kv, "distance", step.StepId));
                        if (Math.Abs(distance) <= 1e-9 || !double.IsFinite(distance))
                        {
                            throw new InvalidOperationException($"OFFSET distance must be finite and non-zero (got {distance}).");
                        }
                        Point3d? sidePt = kv.TryGetValue("side_point", out string? spRaw)
                            ? ToWcs(ParsePt2(spRaw), activeUcs)
                            : null;
                        string? layerOverride = kv.GetValueOrDefault("layer");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        if (!string.IsNullOrWhiteSpace(layerOverride))
                        {
                            EnsureLayer(tr, db, layerOverride);
                        }
                        var ms = OpenModelSpace(tr, db);
                        foreach (ObjectId sid in sources)
                        {
                            if (tr.GetObject(sid, OpenMode.ForRead) is not Curve curve)
                            {
                                throw new InvalidOperationException($"OFFSET source handle '{HandleHex(sid)}' is not a Curve.");
                            }
                            DBObjectCollection? chosen = sidePt is null
                                ? curve.GetOffsetCurves(distance)
                                : PickClosestOffset(curve, Math.Abs(distance), sidePt.Value);
                            if (chosen is null || chosen.Count == 0)
                            {
                                throw new InvalidOperationException($"OFFSET produced no geometry for step '{step.StepId}'.");
                            }
                            foreach (DBObject obj in chosen)
                            {
                                if (obj is Entity ent)
                                {
                                    ent.Layer = !string.IsNullOrWhiteSpace(layerOverride) ? layerOverride : curve.Layer;
                                    ObjectId oid = ms.AppendEntity(ent);
                                    tr.AddNewlyCreatedDBObject(ent, true);
                                    createdIds.Add(oid);
                                    created.Add(HandleHex(oid));
                                }
                                else
                                {
                                    obj.Dispose();
                                }
                            }
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "MIRROR":
                    {
                        List<ObjectId> sources = ResolveStepRefs(stepHandles, GetReq(kv, "source", step.StepId), step.StepId, "MIRROR");
                        Point3d p1 = ToWcs(ParsePt2(GetReq(kv, "axis_p1", step.StepId)), activeUcs);
                        Point3d p2 = ToWcs(ParsePt2(GetReq(kv, "axis_p2", step.StepId)), activeUcs);
                        if (p1.DistanceTo(p2) <= 1e-9)
                        {
                            throw new InvalidOperationException($"MIRROR axis points must be distinct in step '{step.StepId}'.");
                        }
                        bool eraseSource = ParseBool(GetOr(kv, "erase_source", "false"), "erase_source", step.StepId);
                        Matrix3d mirror = Matrix3d.Mirroring(new Line3d(p1, p2));
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        var ms = OpenModelSpace(tr, db);
                        foreach (ObjectId sid in sources)
                        {
                            var srcEnt = (Entity)tr.GetObject(sid, eraseSource ? OpenMode.ForWrite : OpenMode.ForRead);
                            if (eraseSource)
                            {
                                srcEnt.TransformBy(mirror);
                                modified.Add(HandleHex(sid));
                                createdIds.Add(sid);
                            }
                            else
                            {
                                var clone = (Entity)srcEnt.Clone();
                                clone.TransformBy(mirror);
                                ObjectId cid = ms.AppendEntity(clone);
                                tr.AddNewlyCreatedDBObject(clone, true);
                                createdIds.Add(cid);
                                created.Add(HandleHex(cid));
                            }
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "MOVE":
                    {
                        List<ObjectId> sources = ResolveStepRefs(stepHandles, GetReq(kv, "source", step.StepId), step.StepId, "MOVE");
                        double dx = ParseDouble(GetReq(kv, "dx", step.StepId));
                        double dy = ParseDouble(GetReq(kv, "dy", step.StepId));
                        Vector3d disp = new Vector3d(dx, dy, 0.0).TransformBy(Matrix3d.Rotation(activeUcsAngleDeg * Math.PI / 180.0, Vector3d.ZAxis, Point3d.Origin));
                        Matrix3d xform = Matrix3d.Displacement(disp);
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        foreach (ObjectId sid in sources)
                        {
                            var ent = (Entity)tr.GetObject(sid, OpenMode.ForWrite);
                            ent.TransformBy(xform);
                            modified.Add(HandleHex(sid));
                            createdIds.Add(sid);
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "COPY":
                    {
                        List<ObjectId> sources = ResolveStepRefs(stepHandles, GetReq(kv, "source", step.StepId), step.StepId, "COPY");
                        double dx = ParseDouble(GetReq(kv, "dx", step.StepId));
                        double dy = ParseDouble(GetReq(kv, "dy", step.StepId));
                        Vector3d disp = new Vector3d(dx, dy, 0.0).TransformBy(Matrix3d.Rotation(activeUcsAngleDeg * Math.PI / 180.0, Vector3d.ZAxis, Point3d.Origin));
                        Matrix3d xform = Matrix3d.Displacement(disp);
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        var ms = OpenModelSpace(tr, db);
                        foreach (ObjectId sid in sources)
                        {
                            var srcEnt = (Entity)tr.GetObject(sid, OpenMode.ForRead);
                            var clone = (Entity)srcEnt.Clone();
                            clone.TransformBy(xform);
                            ObjectId cid = ms.AppendEntity(clone);
                            tr.AddNewlyCreatedDBObject(clone, true);
                            createdIds.Add(cid);
                            created.Add(HandleHex(cid));
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "ROTATE":
                    {
                        List<ObjectId> sources = ResolveStepRefs(stepHandles, GetReq(kv, "source", step.StepId), step.StepId, "ROTATE");
                        Point3d center = ToWcs(ParsePt2(GetReq(kv, "center", step.StepId)), activeUcs);
                        double angleDeg = ParseDouble(GetReq(kv, "angle_deg", step.StepId));
                        Matrix3d rot = Matrix3d.Rotation(angleDeg * Math.PI / 180.0, Vector3d.ZAxis, center);
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        foreach (ObjectId sid in sources)
                        {
                            var ent = (Entity)tr.GetObject(sid, OpenMode.ForWrite);
                            ent.TransformBy(rot);
                            modified.Add(HandleHex(sid));
                            createdIds.Add(sid);
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "ERASE":
                    {
                        List<ObjectId> targets = ResolveStepRefs(stepHandles, GetReq(kv, "target", step.StepId), step.StepId, "ERASE");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        foreach (ObjectId tid in targets)
                        {
                            if (tid.IsErased)
                            {
                                continue;
                            }
                            var ent = (Entity)tr.GetObject(tid, OpenMode.ForWrite);
                            string h = HandleHex(tid);
                            ent.Erase(true);
                            erased.Add(h);
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "FILLET":
                    {
                        double radius = ParseDouble(GetReq(kv, "radius", step.StepId));
                        if (radius <= 0.0 || !double.IsFinite(radius))
                        {
                            throw new InvalidOperationException($"FILLET radius must be > 0 (got {radius}).");
                        }
                        List<ObjectId> targets = ResolveStepRefs(stepHandles, GetReq(kv, "target", step.StepId), step.StepId, "FILLET");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        if (targets.Count == 1)
                        {
                            if (tr.GetObject(targets[0], OpenMode.ForWrite) is not Polyline pl
                                || !pl.Closed
                                || pl.NumberOfVertices != 4)
                            {
                                throw new InvalidOperationException(
                                    $"FILLET single-target mode requires a closed 4-vertex polyline ('{GetReq(kv, "target", step.StepId)}').");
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
                            modified.Add(HandleHex(pl.ObjectId));
                            createdIds.Add(pl.ObjectId);
                        }
                        else if (targets.Count == 2)
                        {
                            if (tr.GetObject(targets[0], OpenMode.ForWrite) is not Line l1
                                || tr.GetObject(targets[1], OpenMode.ForWrite) is not Line l2)
                            {
                                throw new InvalidOperationException($"FILLET 2-target mode requires two LINE entities on step '{step.StepId}'.");
                            }
                            Arc filletArc = FilletTwoLines(l1, l2, radius, step.StepId);
                            var ms = OpenModelSpace(tr, db);
                            ObjectId aid = ms.AppendEntity(filletArc);
                            tr.AddNewlyCreatedDBObject(filletArc, true);
                            modified.Add(HandleHex(l1.ObjectId));
                            modified.Add(HandleHex(l2.ObjectId));
                            created.Add(HandleHex(aid));
                            createdIds.Add(aid);
                        }
                        else
                        {
                            throw new InvalidOperationException($"FILLET expects 1 polyline or 2 line targets on step '{step.StepId}'.");
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "CHAMFER":
                    {
                        double distA = ParseDouble(GetReq(kv, "dist_a", step.StepId));
                        double distB = kv.TryGetValue("dist_b", out string? dbRaw) ? ParseDouble(dbRaw) : distA;
                        if (distA <= 0.0 || distB <= 0.0 || !double.IsFinite(distA) || !double.IsFinite(distB))
                        {
                            throw new InvalidOperationException($"CHAMFER distances must be finite and > 0 ({distA}, {distB}).");
                        }
                        List<ObjectId> targets = ResolveStepRefs(stepHandles, GetReq(kv, "target", step.StepId), step.StepId, "CHAMFER");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        if (targets.Count == 1)
                        {
                            if (tr.GetObject(targets[0], OpenMode.ForWrite) is not Polyline pl
                                || !pl.Closed
                                || pl.NumberOfVertices != 4)
                            {
                                throw new InvalidOperationException($"CHAMFER single-target mode requires a closed 4-vertex polyline on step '{step.StepId}'.");
                            }
                            List<Point2d> chamfered = ComputeChamferedRect(pl, distA, distB);
                            int origCount = pl.NumberOfVertices;
                            for (int i = 0; i < chamfered.Count; i++)
                            {
                                pl.AddVertexAt(origCount + i, chamfered[i], 0.0, 0.0, 0.0);
                            }
                            for (int i = 0; i < origCount; i++)
                            {
                                pl.RemoveVertexAt(0);
                            }
                            pl.Closed = true;
                            modified.Add(HandleHex(pl.ObjectId));
                            createdIds.Add(pl.ObjectId);
                        }
                        else if (targets.Count == 2)
                        {
                            if (tr.GetObject(targets[0], OpenMode.ForWrite) is not Line l1
                                || tr.GetObject(targets[1], OpenMode.ForWrite) is not Line l2)
                            {
                                throw new InvalidOperationException($"CHAMFER 2-target mode requires two LINE entities on step '{step.StepId}'.");
                            }
                            Line bevel = ChamferTwoLines(l1, l2, distA, distB, step.StepId);
                            var ms = OpenModelSpace(tr, db);
                            ObjectId bid = ms.AppendEntity(bevel);
                            tr.AddNewlyCreatedDBObject(bevel, true);
                            modified.Add(HandleHex(l1.ObjectId));
                            modified.Add(HandleHex(l2.ObjectId));
                            created.Add(HandleHex(bid));
                            createdIds.Add(bid);
                        }
                        else
                        {
                            throw new InvalidOperationException($"CHAMFER expects 1 polyline or 2 line targets on step '{step.StepId}'.");
                        }
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "TRIM":
                    {
                        List<ObjectId> targets = ResolveStepRefs(stepHandles, GetReq(kv, "target", step.StepId), step.StepId, "TRIM");
                        List<ObjectId> cutters = ResolveStepRefs(stepHandles, GetReq(kv, "boundary", step.StepId), step.StepId, "TRIM");
                        Point3d keepPt = ToWcs(ParsePt2(GetReq(kv, "keep_point", step.StepId)), activeUcs);
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        if (tr.GetObject(targets[0], OpenMode.ForWrite) is not Line line)
                        {
                            throw new InvalidOperationException($"TRIM currently requires a LINE target on step '{step.StepId}'.");
                        }
                        var cuts = new List<double>();
                        Vector3d dir = line.EndPoint - line.StartPoint;
                        double len = dir.Length;
                        if (len <= 1e-9)
                        {
                            throw new InvalidOperationException($"TRIM target line has zero length on step '{step.StepId}'.");
                        }
                        foreach (ObjectId cid in cutters)
                        {
                            var cutter = (Entity)tr.GetObject(cid, OpenMode.ForRead);
                            var pts = new Point3dCollection();
                            line.IntersectWith(cutter, Intersect.OnBothOperands, pts, IntPtr.Zero, IntPtr.Zero);
                            foreach (Point3d ip in pts)
                            {
                                double t = ((ip - line.StartPoint).DotProduct(dir)) / (len * len);
                                if (t > 1e-6 && t < 1.0 - 1e-6)
                                {
                                    cuts.Add(t);
                                }
                            }
                        }
                        if (cuts.Count == 0)
                        {
                            throw new InvalidOperationException($"TRIM found no interior intersection with boundary on step '{step.StepId}'.");
                        }
                        cuts.Add(0.0);
                        cuts.Add(1.0);
                        cuts.Sort();
                        double tKeep = Math.Clamp(((keepPt - line.StartPoint).DotProduct(dir)) / (len * len), 0.0, 1.0);
                        int keepIdx = 0;
                        double bestDist = double.PositiveInfinity;
                        for (int i = 0; i < cuts.Count - 1; i++)
                        {
                            double mid = 0.5 * (cuts[i] + cuts[i + 1]);
                            double d = Math.Abs(tKeep - mid);
                            if (tKeep >= cuts[i] && tKeep <= cuts[i + 1])
                            {
                                keepIdx = i;
                                break;
                            }
                            if (d < bestDist)
                            {
                                bestDist = d;
                                keepIdx = i;
                            }
                        }
                        Point3d origStart = line.StartPoint;
                        line.StartPoint = origStart + dir * cuts[keepIdx];
                        line.EndPoint = origStart + dir * cuts[keepIdx + 1];
                        modified.Add(HandleHex(line.ObjectId));
                        createdIds.Add(line.ObjectId);
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "EXTEND":
                    {
                        List<ObjectId> targets = ResolveStepRefs(stepHandles, GetReq(kv, "target", step.StepId), step.StepId, "EXTEND");
                        List<ObjectId> bounds = ResolveStepRefs(stepHandles, GetReq(kv, "boundary", step.StepId), step.StepId, "EXTEND");
                        string endMode = GetOr(kv, "end", "end").ToLowerInvariant();
                        if (endMode != "start" && endMode != "end")
                        {
                            throw new InvalidOperationException($"EXTEND 'end=' must be 'start' or 'end' on step '{step.StepId}'.");
                        }
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        if (tr.GetObject(targets[0], OpenMode.ForWrite) is not Line line)
                        {
                            throw new InvalidOperationException($"EXTEND currently requires a LINE target on step '{step.StepId}'.");
                        }
                        Vector3d dir = line.EndPoint - line.StartPoint;
                        double len = dir.Length;
                        if (len <= 1e-9)
                        {
                            throw new InvalidOperationException($"EXTEND target line has zero length on step '{step.StepId}'.");
                        }
                        Point3d? bestPt = null;
                        double bestGap = double.PositiveInfinity;
                        foreach (ObjectId bid in bounds)
                        {
                            var boundary = (Entity)tr.GetObject(bid, OpenMode.ForRead);
                            var pts = new Point3dCollection();
                            line.IntersectWith(boundary, Intersect.ExtendThis, pts, IntPtr.Zero, IntPtr.Zero);
                            foreach (Point3d ip in pts)
                            {
                                double t = ((ip - line.StartPoint).DotProduct(dir)) / (len * len);
                                if (endMode == "end" && t > 1.0 + 1e-6)
                                {
                                    double gap = (t - 1.0) * len;
                                    if (gap < bestGap) { bestGap = gap; bestPt = ip; }
                                }
                                else if (endMode == "start" && t < -1e-6)
                                {
                                    double gap = (-t) * len;
                                    if (gap < bestGap) { bestGap = gap; bestPt = ip; }
                                }
                            }
                        }
                        if (bestPt is null)
                        {
                            throw new InvalidOperationException($"EXTEND found no forward boundary intersection on step '{step.StepId}'.");
                        }
                        if (endMode == "end")
                        {
                            line.EndPoint = bestPt.Value;
                        }
                        else
                        {
                            line.StartPoint = bestPt.Value;
                        }
                        modified.Add(HandleHex(line.ObjectId));
                        createdIds.Add(line.ObjectId);
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "ARRAY":
                    {
                        string mode = GetReq(kv, "mode", step.StepId).ToLowerInvariant();
                        switch (mode)
                        {
                            case "polar":
                                ExecuteArrayPolar(db, step.StepId, kv, stepHandles, activeUcs, createdIds, created);
                                break;
                            case "rect":
                                ExecuteArrayRect(db, step.StepId, kv, stepHandles, activeUcsAngleDeg, createdIds, created);
                                break;
                            case "path":
                                ExecuteArrayPath(db, step.StepId, kv, stepHandles, createdIds, created);
                                break;
                            default:
                                throw new InvalidOperationException($"ARRAY mode must be 'polar', 'rect', or 'path' (got '{mode}' on step '{step.StepId}').");
                        }
                        break;
                    }

                    case "ARRAYPOLAR":
                        ExecuteArrayPolar(db, step.StepId, kv, stepHandles, activeUcs, createdIds, created);
                        break;

                    case "ARRAYRECT":
                        ExecuteArrayRect(db, step.StepId, kv, stepHandles, activeUcsAngleDeg, createdIds, created);
                        break;

                    case "ARRAYPATH":
                        ExecuteArrayPath(db, step.StepId, kv, stepHandles, createdIds, created);
                        break;

                    case "HATCH":
                    {
                        List<ObjectId> boundaryIds = ResolveStepRefs(stepHandles, GetReq(kv, "boundary", step.StepId), step.StepId, "HATCH");
                        string pattern = GetOr(kv, "pattern", "ANSI31");
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var hatch = new Hatch { Layer = layer };
                        ObjectId hid = ms.AppendEntity(hatch);
                        tr.AddNewlyCreatedDBObject(hatch, true);
                        hatch.SetHatchPattern(HatchPatternType.PreDefined, pattern);
                        if (kv.TryGetValue("scale", out string? scRaw))
                        {
                            double sc = ParseDouble(scRaw);
                            if (sc <= 0.0) throw new InvalidOperationException($"HATCH scale must be > 0 (got {sc}).");
                            hatch.PatternScale = sc;
                        }
                        if (kv.TryGetValue("angle_deg", out string? angRaw))
                        {
                            hatch.PatternAngle = ParseDouble(angRaw) * Math.PI / 180.0;
                        }
                        hatch.Associative = false;
                        var ids = new ObjectIdCollection();
                        foreach (ObjectId bid in boundaryIds)
                        {
                            ids.Add(bid);
                        }
                        hatch.AppendLoop(HatchLoopTypes.Default, ids);
                        hatch.EvaluateHatch(true);
                        createdIds.Add(hid);
                        created.Add(HandleHex(hid));
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "DIMLINEAR":
                    case "DIMALIGNED":
                    {
                        string? anchorRef = kv.GetValueOrDefault("anchor");
                        if (!string.IsNullOrEmpty(anchorRef) && !stepHandles.ContainsKey(anchorRef))
                        {
                            throw new InvalidOperationException(
                                $"{cmd} step '{step.StepId}' depends on missing/unexecuted anchor step '{anchorRef}'.");
                        }
                        Point2d p1 = ParsePt2(GetReq(kv, "p1", step.StepId));
                        Point2d p2 = ParsePt2(GetReq(kv, "p2", step.StepId));
                        Point2d dimPt = kv.TryGetValue("dim_line", out string? dp)
                            ? ParsePt2(dp)
                            : new Point2d(
                                cmd == "DIMALIGNED" ? (p1.X + p2.X) * 0.5 : p2.X,
                                Math.Min(p1.Y, p2.Y) - 15.0);
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        Dimension dim = cmd == "DIMALIGNED"
                            ? new AlignedDimension(
                                ToWcs(p1, activeUcs),
                                ToWcs(p2, activeUcs),
                                ToWcs(dimPt, activeUcs),
                                string.Empty,
                                db.Dimstyle)
                            : new RotatedDimension(
                                activeUcsAngleDeg * Math.PI / 180.0,
                                ToWcs(p1, activeUcs),
                                ToWcs(p2, activeUcs),
                                ToWcs(dimPt, activeUcs),
                                string.Empty,
                                db.Dimstyle);
                        dim.Layer = layer;
                        ObjectId did = ms.AppendEntity(dim);
                        tr.AddNewlyCreatedDBObject(dim, true);
                        createdIds.Add(did);
                        created.Add(HandleHex(did));
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "DIMRADIUS":
                    {
                        string? anchorRef = kv.GetValueOrDefault("anchor");
                        if (!string.IsNullOrEmpty(anchorRef) && !stepHandles.ContainsKey(anchorRef))
                        {
                            throw new InvalidOperationException(
                                $"DIMRADIUS step '{step.StepId}' depends on missing/unexecuted anchor step '{anchorRef}'.");
                        }
                        Point2d center = ParsePt2(GetReq(kv, "center", step.StepId));
                        Point2d chordPt = ParsePt2(GetReq(kv, "chord_point", step.StepId));
                        double leaderLen = kv.TryGetValue("leader_length", out string? ll)
                            ? ParseDouble(ll)
                            : 5.0;
                        if (leaderLen <= 0.0)
                        {
                            throw new InvalidOperationException(
                                $"DIMRADIUS step '{step.StepId}' leader_length must be > 0 (got {leaderLen}).");
                        }
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var dim = new RadialDimension(
                            ToWcs(center, activeUcs),
                            ToWcs(chordPt, activeUcs),
                            leaderLen,
                            string.Empty,
                            db.Dimstyle)
                        {
                            Layer = layer,
                        };
                        ObjectId did = ms.AppendEntity(dim);
                        tr.AddNewlyCreatedDBObject(dim, true);
                        createdIds.Add(did);
                        created.Add(HandleHex(did));
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "TEXT":
                    {
                        string textVal = GetReq(kv, "text", step.StepId);
                        Point2d pos = ParsePt2(GetReq(kv, "position", step.StepId));
                        double height = ParseDouble(GetOr(kv, "height", "2.5"));
                        if (height <= 0.0) throw new InvalidOperationException($"TEXT height must be > 0 (got {height}).");
                        double rotDeg = ParseDouble(GetOr(kv, "rotation_deg", "0")) + activeUcsAngleDeg;
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var txt = new DBText
                        {
                            TextString = textVal,
                            Position = ToWcs(pos, activeUcs),
                            Height = height,
                            Rotation = rotDeg * Math.PI / 180.0,
                            Layer = layer,
                        };
                        ObjectId tid = ms.AppendEntity(txt);
                        tr.AddNewlyCreatedDBObject(txt, true);
                        createdIds.Add(tid);
                        created.Add(HandleHex(tid));
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "MTEXT":
                    {
                        string textVal = GetReq(kv, "text", step.StepId);
                        Point2d pos = ParsePt2(GetReq(kv, "position", step.StepId));
                        double height = ParseDouble(GetOr(kv, "height", "2.5"));
                        if (height <= 0.0) throw new InvalidOperationException($"MTEXT height must be > 0 (got {height}).");
                        double width = ParseDouble(GetOr(kv, "width", "0"));
                        if (width < 0.0) throw new InvalidOperationException($"MTEXT width must be >= 0 (got {width}).");
                        double rotDeg = ParseDouble(GetOr(kv, "rotation_deg", "0")) + activeUcsAngleDeg;
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var mt = new MText
                        {
                            Contents = textVal,
                            Location = ToWcs(pos, activeUcs),
                            TextHeight = height,
                            Width = width,
                            Rotation = rotDeg * Math.PI / 180.0,
                            Layer = layer,
                        };
                        ObjectId mid = ms.AppendEntity(mt);
                        tr.AddNewlyCreatedDBObject(mt, true);
                        createdIds.Add(mid);
                        created.Add(HandleHex(mid));
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "INSERT":
                    {
                        string blockName = GetReq(kv, "block", step.StepId);
                        Point2d pos = ParsePt2(GetReq(kv, "position", step.StepId));
                        double scale = ParseDouble(GetOr(kv, "scale", "1"));
                        if (Math.Abs(scale) <= 1e-9) throw new InvalidOperationException($"INSERT scale must be non-zero (got {scale}).");
                        double rotDeg = ParseDouble(GetOr(kv, "rotation_deg", "0")) + activeUcsAngleDeg;
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                        if (!bt.Has(blockName))
                        {
                            throw new InvalidOperationException($"INSERT block '{blockName}' does not exist in BlockTable (step '{step.StepId}').");
                        }
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var br = new BlockReference(ToWcs(pos, activeUcs), bt[blockName])
                        {
                            ScaleFactors = new Scale3d(scale, scale, scale),
                            Rotation = rotDeg * Math.PI / 180.0,
                            Layer = layer,
                        };
                        ObjectId bid = ms.AppendEntity(br);
                        tr.AddNewlyCreatedDBObject(br, true);
                        createdIds.Add(bid);
                        created.Add(HandleHex(bid));
                        tr.Commit();
                        stepHandles[step.StepId] = createdIds;
                        break;
                    }

                    case "MINSERT":
                    {
                        string blockName = GetReq(kv, "block", step.StepId);
                        Point2d pos = ParsePt2(GetReq(kv, "position", step.StepId));
                        int rows = ParseInt(GetReq(kv, "rows", step.StepId), "rows", step.StepId);
                        int cols = ParseInt(GetReq(kv, "cols", step.StepId), "cols", step.StepId);
                        double rowSpacing = ParseDouble(GetReq(kv, "row_spacing", step.StepId));
                        double colSpacing = ParseDouble(GetReq(kv, "col_spacing", step.StepId));
                        long totalItems = (long)rows * cols;
                        if (rows < 1 || cols < 1 || rows > MaxArrayItems || cols > MaxArrayItems || totalItems < 2 || totalItems > MaxArrayItems)
                        {
                            throw new InvalidOperationException($"MINSERT requires rows>=1, cols>=1, and 2 <= rows*cols <= {MaxArrayItems} (got {rows}x{cols}).");
                        }
                        double scale = ParseDouble(GetOr(kv, "scale", "1"));
                        if (Math.Abs(scale) <= 1e-9) throw new InvalidOperationException($"MINSERT scale must be non-zero (got {scale}).");
                        double rotDeg = ParseDouble(GetOr(kv, "rotation_deg", "0")) + activeUcsAngleDeg;
                        string layer = GetOr(kv, "layer", "0");
                        using Transaction tr = db.TransactionManager.StartTransaction();
                        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
                        if (!bt.Has(blockName))
                        {
                            throw new InvalidOperationException($"MINSERT block '{blockName}' does not exist in BlockTable (step '{step.StepId}').");
                        }
                        EnsureLayer(tr, db, layer);
                        var ms = OpenModelSpace(tr, db);
                        var mi = new MInsertBlock(ToWcs(pos, activeUcs), bt[blockName], (short)cols, (short)rows, colSpacing, rowSpacing)
                        {
                            ScaleFactors = new Scale3d(scale, scale, scale),
                            Rotation = rotDeg * Math.PI / 180.0,
                            Layer = layer,
                        };
                        ObjectId mid = ms.AppendEntity(mi);
                        tr.AddNewlyCreatedDBObject(mi, true);
                        createdIds.Add(mid);
                        created.Add(HandleHex(mid));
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

    private static void ExecuteArrayPolar(
        Database db,
        string stepId,
        Dictionary<string, string> kv,
        Dictionary<string, List<ObjectId>> stepHandles,
        Matrix3d activeUcs,
        List<ObjectId> createdIds,
        List<string> created)
    {
        List<ObjectId> seeds = ResolveStepRefs(stepHandles, GetReq(kv, "source", stepId), stepId, "ARRAYPOLAR");
        Point2d center = ParsePt2(GetReq(kv, "center", stepId));
        int count = ParseInt(GetReq(kv, "count", stepId), "count", stepId);
        double stepDeg = ParseDouble(GetReq(kv, "step_deg", stepId));
        if (count < 2 || count > MaxArrayItems)
        {
            throw new InvalidOperationException($"ARRAYPOLAR count must be between 2 and {MaxArrayItems} (got {count}).");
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
                created.Add(HandleHex(cid));
            }
        }
        tr.Commit();
        stepHandles[stepId] = createdIds;
    }

    private static void ExecuteArrayRect(
        Database db,
        string stepId,
        Dictionary<string, string> kv,
        Dictionary<string, List<ObjectId>> stepHandles,
        double activeUcsAngleDeg,
        List<ObjectId> createdIds,
        List<string> created)
    {
        List<ObjectId> seeds = ResolveStepRefs(stepHandles, GetReq(kv, "source", stepId), stepId, "ARRAYRECT");
        int rows = ParseInt(GetReq(kv, "rows", stepId), "rows", stepId);
        int cols = ParseInt(GetReq(kv, "cols", stepId), "cols", stepId);
        double rowSpacing = ParseDouble(GetReq(kv, "row_spacing", stepId));
        double colSpacing = ParseDouble(GetReq(kv, "col_spacing", stepId));
        long totalItems = (long)rows * cols;
        if (rows < 1 || cols < 1 || rows > MaxArrayItems || cols > MaxArrayItems || totalItems < 2 || totalItems > MaxArrayItems)
        {
            throw new InvalidOperationException($"ARRAYRECT requires rows>=1, cols>=1, and 2 <= rows*cols <= {MaxArrayItems} (got {rows}x{cols}).");
        }
        Matrix3d rotUcs = Matrix3d.Rotation(activeUcsAngleDeg * Math.PI / 180.0, Vector3d.ZAxis, Point3d.Origin);
        using Transaction tr = db.TransactionManager.StartTransaction();
        var ms = OpenModelSpace(tr, db);
        createdIds.AddRange(seeds);
        for (int r = 0; r < rows; r++)
        {
            for (int c = 0; c < cols; c++)
            {
                if (r == 0 && c == 0) continue;
                Vector3d disp = new Vector3d(c * colSpacing, r * rowSpacing, 0.0).TransformBy(rotUcs);
                Matrix3d xform = Matrix3d.Displacement(disp);
                foreach (ObjectId sid in seeds)
                {
                    var seedEnt = (Entity)tr.GetObject(sid, OpenMode.ForRead);
                    var clone = (Entity)seedEnt.Clone();
                    clone.TransformBy(xform);
                    ObjectId cid = ms.AppendEntity(clone);
                    tr.AddNewlyCreatedDBObject(clone, true);
                    createdIds.Add(cid);
                    created.Add(HandleHex(cid));
                }
            }
        }
        tr.Commit();
        stepHandles[stepId] = createdIds;
    }

    private static void ExecuteArrayPath(
        Database db,
        string stepId,
        Dictionary<string, string> kv,
        Dictionary<string, List<ObjectId>> stepHandles,
        List<ObjectId> createdIds,
        List<string> created)
    {
        List<ObjectId> seeds = ResolveStepRefs(stepHandles, GetReq(kv, "source", stepId), stepId, "ARRAYPATH");
        List<ObjectId> pathIds = ResolveStepRefs(stepHandles, GetReq(kv, "path", stepId), stepId, "ARRAYPATH");
        if (pathIds.Count != 1)
        {
            throw new InvalidOperationException($"ARRAYPATH requires exactly 1 path curve (got {pathIds.Count} on step '{stepId}').");
        }
        int count = ParseInt(GetReq(kv, "count", stepId), "count", stepId);
        if (count < 2 || count > MaxArrayItems)
        {
            throw new InvalidOperationException($"ARRAYPATH count must be between 2 and {MaxArrayItems} (got {count}).");
        }
        bool align = ParseBool(GetOr(kv, "align", "true"), "align", stepId);
        using Transaction tr = db.TransactionManager.StartTransaction();
        if (tr.GetObject(pathIds[0], OpenMode.ForRead) is not Curve pathCurve)
        {
            throw new InvalidOperationException($"ARRAYPATH path on step '{stepId}' must be a Curve.");
        }
        double totalLen = pathCurve.GetDistanceAtParameter(pathCurve.EndParam);
        if (totalLen <= 1e-9)
        {
            throw new InvalidOperationException($"ARRAYPATH path curve has zero length on step '{stepId}'.");
        }
        double stepDist = pathCurve.Closed ? totalLen / count : totalLen / (count - 1);
        Point3d p0 = pathCurve.GetPointAtDist(0.0);
        Vector3d t0 = pathCurve.GetFirstDerivative(pathCurve.StartParam);
        double ang0 = Math.Atan2(t0.Y, t0.X);
        var ms = OpenModelSpace(tr, db);
        createdIds.AddRange(seeds);
        for (int k = 1; k < count; k++)
        {
            double dist = Math.Min(stepDist * k, totalLen);
            Point3d pk = pathCurve.GetPointAtDist(dist);
            double paramK = pathCurve.GetParameterAtDistance(dist);
            Vector3d tk = pathCurve.GetFirstDerivative(paramK);
            double angK = Math.Atan2(tk.Y, tk.X);
            Matrix3d xform = align
                ? Matrix3d.Displacement(pk - Point3d.Origin)
                    * Matrix3d.Rotation(angK - ang0, Vector3d.ZAxis, Point3d.Origin)
                    * Matrix3d.Displacement(Point3d.Origin - p0)
                : Matrix3d.Displacement(pk - p0);
            foreach (ObjectId sid in seeds)
            {
                var seedEnt = (Entity)tr.GetObject(sid, OpenMode.ForRead);
                var clone = (Entity)seedEnt.Clone();
                clone.TransformBy(xform);
                ObjectId cid = ms.AppendEntity(clone);
                tr.AddNewlyCreatedDBObject(clone, true);
                createdIds.Add(cid);
                created.Add(HandleHex(cid));
            }
        }
        tr.Commit();
        stepHandles[stepId] = createdIds;
    }

    private static DBObjectCollection PickClosestOffset(Curve curve, double absDist, Point3d sidePt)
    {
        DBObjectCollection pos = curve.GetOffsetCurves(absDist);
        DBObjectCollection neg = curve.GetOffsetCurves(-absDist);
        double dPos = MinDistToCurveSet(pos, sidePt);
        double dNeg = MinDistToCurveSet(neg, sidePt);
        if (dPos <= dNeg)
        {
            DisposeCollection(neg);
            return pos;
        }
        DisposeCollection(pos);
        return neg;
    }

    private static double MinDistToCurveSet(DBObjectCollection objs, Point3d pt)
    {
        double best = double.PositiveInfinity;
        foreach (DBObject obj in objs)
        {
            if (obj is Curve c)
            {
                double d = c.GetClosestPointTo(pt, false).DistanceTo(pt);
                if (d < best) best = d;
            }
        }
        return best;
    }

    private static void DisposeCollection(DBObjectCollection objs)
    {
        foreach (DBObject o in objs) o.Dispose();
    }

    private static Arc FilletTwoLines(Line l1, Line l2, double r, string stepId)
    {
        Point2d ip = IntersectLines2d(l1, l2, stepId, "FILLET");
        (Point2d far1, Vector2d u1, bool startIsFar1) = AwayFromCorner(l1, ip);
        (Point2d far2, Vector2d u2, bool startIsFar2) = AwayFromCorner(l2, ip);
        double dot = Math.Clamp(u1.DotProduct(u2), -1.0, 1.0);
        double angle = Math.Acos(dot);
        if (angle <= 1e-4 || Math.PI - angle <= 1e-4)
        {
            throw new InvalidOperationException($"FILLET lines are nearly parallel on step '{stepId}'.");
        }
        double setback = r / Math.Tan(angle * 0.5);
        if (setback >= far1.GetDistanceTo(ip) - 1e-9 || setback >= far2.GetDistanceTo(ip) - 1e-9)
        {
            throw new InvalidOperationException($"FILLET radius {r} exceeds line lengths on step '{stepId}'.");
        }
        Point2d t1 = ip + u1 * setback;
        Point2d t2 = ip + u2 * setback;
        Vector2d bisector = (u1 + u2).GetNormal();
        Point2d center = ip + bisector * (r / Math.Sin(angle * 0.5));
        if (startIsFar1) l1.EndPoint = new Point3d(t1.X, t1.Y, 0.0); else l1.StartPoint = new Point3d(t1.X, t1.Y, 0.0);
        if (startIsFar2) l2.EndPoint = new Point3d(t2.X, t2.Y, 0.0); else l2.StartPoint = new Point3d(t2.X, t2.Y, 0.0);
        double a1 = Math.Atan2(t1.Y - center.Y, t1.X - center.X);
        double a2 = Math.Atan2(t2.Y - center.Y, t2.X - center.X);
        double ccw12 = NormalizeAngle(a2 - a1);
        (double sAng, double eAng) = ccw12 <= Math.PI ? (a1, a2) : (a2, a1);
        return new Arc(new Point3d(center.X, center.Y, 0.0), Vector3d.ZAxis, r, sAng, eAng) { Layer = l1.Layer };
    }

    private static Line ChamferTwoLines(Line l1, Line l2, double d1, double d2, string stepId)
    {
        Point2d ip = IntersectLines2d(l1, l2, stepId, "CHAMFER");
        (Point2d far1, Vector2d u1, bool startIsFar1) = AwayFromCorner(l1, ip);
        (Point2d far2, Vector2d u2, bool startIsFar2) = AwayFromCorner(l2, ip);
        if (d1 >= far1.GetDistanceTo(ip) - 1e-9 || d2 >= far2.GetDistanceTo(ip) - 1e-9)
        {
            throw new InvalidOperationException($"CHAMFER setbacks ({d1}, {d2}) exceed line lengths on step '{stepId}'.");
        }
        Point2d c1 = ip + u1 * d1;
        Point2d c2 = ip + u2 * d2;
        if (startIsFar1) l1.EndPoint = new Point3d(c1.X, c1.Y, 0.0); else l1.StartPoint = new Point3d(c1.X, c1.Y, 0.0);
        if (startIsFar2) l2.EndPoint = new Point3d(c2.X, c2.Y, 0.0); else l2.StartPoint = new Point3d(c2.X, c2.Y, 0.0);
        return new Line(new Point3d(c1.X, c1.Y, 0.0), new Point3d(c2.X, c2.Y, 0.0)) { Layer = l1.Layer };
    }

    private static Point2d IntersectLines2d(Line l1, Line l2, string stepId, string op)
    {
        var p1 = new Point2d(l1.StartPoint.X, l1.StartPoint.Y);
        var p2 = new Point2d(l1.EndPoint.X, l1.EndPoint.Y);
        var p3 = new Point2d(l2.StartPoint.X, l2.StartPoint.Y);
        var p4 = new Point2d(l2.EndPoint.X, l2.EndPoint.Y);
        Vector2d r = p2 - p1;
        Vector2d s = p4 - p3;
        double denom = r.X * s.Y - r.Y * s.X;
        if (Math.Abs(denom) <= 1e-9)
        {
            throw new InvalidOperationException($"{op} lines are parallel or collinear on step '{stepId}'.");
        }
        Vector2d qp = p3 - p1;
        double t = (qp.X * s.Y - qp.Y * s.X) / denom;
        return p1 + r * t;
    }

    private static (Point2d Far, Vector2d UnitAway, bool StartIsFar) AwayFromCorner(Line line, Point2d ip)
    {
        var s = new Point2d(line.StartPoint.X, line.StartPoint.Y);
        var e = new Point2d(line.EndPoint.X, line.EndPoint.Y);
        bool startIsFar = s.GetDistanceTo(ip) >= e.GetDistanceTo(ip);
        Point2d far = startIsFar ? s : e;
        Vector2d vec = far - ip;
        return (far, vec.GetNormal(), startIsFar);
    }

    private static double NormalizeAngle(double a)
    {
        const double TwoPi = Math.PI * 2.0;
        double r = a % TwoPi;
        return r < 0.0 ? r + TwoPi : r;
    }

    private static List<(Point2d Pt, double Bulge)> ComputeFilletedRect(Polyline pl, double r)
    {
        var verts = new Point2d[4];
        for (int i = 0; i < 4; i++) verts[i] = pl.GetPoint2dAt(i);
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

    private static List<Point2d> ComputeChamferedRect(Polyline pl, double dA, double dB)
    {
        var verts = new Point2d[4];
        for (int i = 0; i < 4; i++) verts[i] = pl.GetPoint2dAt(i);
        var result = new List<Point2d>(8);
        for (int i = 0; i < 4; i++)
        {
            Point2d prev = verts[(i + 3) % 4];
            Point2d curr = verts[i];
            Point2d next = verts[(i + 1) % 4];
            Vector2d vIn = curr - prev;
            Vector2d vOut = next - curr;
            double lenIn = vIn.Length;
            double lenOut = vOut.Length;
            if (lenIn <= dA + dB + 1e-9 || lenOut <= dA + dB + 1e-9)
            {
                throw new InvalidOperationException(
                    $"CHAMFER distances ({dA}, {dB}) too large for rectangle edge lengths ({lenIn:F2}, {lenOut:F2}).");
            }
            result.Add(curr - vIn.GetNormal() * dA);
            result.Add(curr + vOut.GetNormal() * dB);
        }
        return result;
    }

    private static List<ObjectId> ResolveStepRefs(
        Dictionary<string, List<ObjectId>> map,
        string rawRefs,
        string stepId,
        string op)
    {
        var outIds = new List<ObjectId>();
        string[] parts = rawRefs.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        if (parts.Length == 0)
        {
            throw new InvalidOperationException($"{op} step '{stepId}' requires at least one prior step reference.");
        }
        foreach (string r in parts)
        {
            if (!map.TryGetValue(r, out List<ObjectId>? ids) || ids.Count == 0)
            {
                throw new InvalidOperationException(
                    $"{op} step '{stepId}' depends on missing/unexecuted step '{r}'.");
            }
            outIds.AddRange(ids);
        }
        return outIds;
    }

    private static string HandleHex(ObjectId id) => id.Handle.ToString().ToUpperInvariant();

    private static BlockTableRecord OpenModelSpace(Transaction tr, Database db)
    {
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        return (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForWrite);
    }

    private static void EnsureLayer(Transaction tr, Database db, string layerName, short? colorAci = null)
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
            Color = Color.FromColorIndex(ColorMethod.ByAci, colorAci ?? 7),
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

    private static int ParseInt(string raw, string key, string stepId) =>
        int.TryParse(raw.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out int v)
            ? v
            : throw new InvalidOperationException($"Invalid integer '{raw}' for '{key}' on step '{stepId}'.");

    private static short ParseShort(string raw, string key, string stepId) =>
        short.TryParse(raw.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out short v)
            ? v
            : throw new InvalidOperationException($"Invalid short integer '{raw}' for '{key}' on step '{stepId}'.");

    private static bool ParseBool(string raw, string key, string stepId) =>
        bool.TryParse(raw.Trim(), out bool v)
            ? v
            : throw new InvalidOperationException($"Invalid boolean '{raw}' for '{key}' on step '{stepId}'.");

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
