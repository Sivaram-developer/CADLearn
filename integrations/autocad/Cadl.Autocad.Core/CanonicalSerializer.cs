// Licensed under the Apache License, Version 2.0.
// Deterministic Database/Transaction entity & UCS serializer (AcDbMgd/AcCoreMgd only; zero UI).

using System;
using System.Collections.Generic;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Geometry;

namespace Cadl.Autocad.Core;

public static class CanonicalSerializer
{
    public static CanonicalEntityRecordDto? TrySerializeEntity(Entity entity)
    {
        string handle = entity.Handle.ToString().ToUpperInvariant();
        string layer = entity.Layer ?? "0";
        short? colorAci = entity.Color.IsByLayer ? null : entity.Color.ColorIndex;
        uint? trueColor = entity.Color.IsByLayer
            ? null
            : (uint)(entity.Color.ColorValue.ToArgb() & 0x00FFFFFF);
        string? linetype = string.Equals(entity.Linetype, "ByLayer", StringComparison.OrdinalIgnoreCase)
            ? null
            : entity.Linetype;
        int? lineweight = entity.LineWeight == LineWeight.ByLayer ? null : (int)entity.LineWeight;

        switch (entity)
        {
            case Line line:
                return new CanonicalEntityRecordDto
                {
                    Handle = handle,
                    EntityType = "LINE",
                    Layer = layer,
                    ColorAci = colorAci,
                    TrueColor = trueColor,
                    Linetype = linetype,
                    Lineweight = lineweight,
                    Extrusion = NonDefaultExtrusion(line.Normal),
                    Start = ToPoint2(line.StartPoint),
                    End = ToPoint2(line.EndPoint),
                };

            case Circle circle:
                return new CanonicalEntityRecordDto
                {
                    Handle = handle,
                    EntityType = "CIRCLE",
                    Layer = layer,
                    ColorAci = colorAci,
                    TrueColor = trueColor,
                    Linetype = linetype,
                    Lineweight = lineweight,
                    Extrusion = NonDefaultExtrusion(circle.Normal),
                    Center = ToPoint2(circle.Center),
                    Radius = circle.Radius,
                };

            case Arc arc:
                return new CanonicalEntityRecordDto
                {
                    Handle = handle,
                    EntityType = "ARC",
                    Layer = layer,
                    ColorAci = colorAci,
                    TrueColor = trueColor,
                    Linetype = linetype,
                    Lineweight = lineweight,
                    Extrusion = NonDefaultExtrusion(arc.Normal),
                    Center = ToPoint2(arc.Center),
                    Start = ToPoint2(arc.StartPoint),
                    End = ToPoint2(arc.EndPoint),
                    Radius = arc.Radius,
                    Detail = new
                    {
                        detail_kind = "arc_angles",
                        start_deg = arc.StartAngle * (180.0 / Math.PI),
                        end_deg = arc.EndAngle * (180.0 / Math.PI),
                        ccw = true,
                    },
                };

            case Polyline pline:
                var verts = new List<VertexBulgeDto>(pline.NumberOfVertices);
                for (int i = 0; i < pline.NumberOfVertices; i++)
                {
                    Point2d p = pline.GetPoint2dAt(i);
                    verts.Add(new VertexBulgeDto
                    {
                        X = p.X,
                        Y = p.Y,
                        Bulge = pline.GetBulgeAt(i),
                    });
                }
                return new CanonicalEntityRecordDto
                {
                    Handle = handle,
                    EntityType = "LWPOLYLINE",
                    Layer = layer,
                    ColorAci = colorAci,
                    TrueColor = trueColor,
                    Linetype = linetype,
                    Lineweight = lineweight,
                    Extrusion = NonDefaultExtrusion(pline.Normal),
                    Start = verts.Count > 0 ? new Point2Dto { X = verts[0].X, Y = verts[0].Y } : null,
                    End = verts.Count > 0
                        ? (pline.Closed
                            ? new Point2Dto { X = verts[0].X, Y = verts[0].Y }
                            : new Point2Dto { X = verts[^1].X, Y = verts[^1].Y })
                        : null,
                    Detail = new
                    {
                        detail_kind = "polyline",
                        vertices = verts,
                        closed = pline.Closed,
                        elevation = pline.Elevation,
                        source = "lwpolyline",
                    },
                };

            case DBText text:
                return new CanonicalEntityRecordDto
                {
                    Handle = handle,
                    EntityType = "TEXT",
                    Layer = layer,
                    ColorAci = colorAci,
                    TrueColor = trueColor,
                    Linetype = linetype,
                    Lineweight = lineweight,
                    Start = ToPoint2(text.Position),
                    TextValue = text.TextString,
                    Detail = new
                    {
                        detail_kind = "text_params",
                        height = text.Height,
                        rotation_deg = text.Rotation * (180.0 / Math.PI),
                    },
                };

            case MText mtext:
                return new CanonicalEntityRecordDto
                {
                    Handle = handle,
                    EntityType = "MTEXT",
                    Layer = layer,
                    ColorAci = colorAci,
                    TrueColor = trueColor,
                    Linetype = linetype,
                    Lineweight = lineweight,
                    Start = ToPoint2(mtext.Location),
                    TextValue = mtext.Contents,
                    Detail = new
                    {
                        detail_kind = "mtext_params",
                        height = mtext.TextHeight,
                        reference_width = mtext.Width,
                        attachment_point = (int)mtext.Attachment,
                        rotation_raw = mtext.Rotation,
                    },
                };

            case BlockReference blkRef:
                return new CanonicalEntityRecordDto
                {
                    Handle = handle,
                    EntityType = "INSERT",
                    Layer = layer,
                    ColorAci = colorAci,
                    TrueColor = trueColor,
                    Linetype = linetype,
                    Lineweight = lineweight,
                    Center = ToPoint2(blkRef.Position),
                    BlockName = blkRef.Name,
                    Detail = new
                    {
                        detail_kind = "insert_params",
                        scale = new Point3Dto
                        {
                            X = blkRef.ScaleFactors.X,
                            Y = blkRef.ScaleFactors.Y,
                            Z = blkRef.ScaleFactors.Z,
                        },
                        rotation_deg = blkRef.Rotation * (180.0 / Math.PI),
                        columns = 1u,
                        rows = 1u,
                        column_spacing = 0.0,
                        row_spacing = 0.0,
                    },
                };

            default:
                return new CanonicalEntityRecordDto
                {
                    Handle = handle,
                    EntityType = entity.GetRXClass().DxfName ?? entity.GetType().Name.ToUpperInvariant(),
                    Layer = layer,
                    ColorAci = colorAci,
                    TrueColor = trueColor,
                    Linetype = linetype,
                    Lineweight = lineweight,
                };
        }
    }

    public static SortedDictionary<string, CanonicalEntityRecordDto> SnapshotModelSpace(Database db)
    {
        var map = new SortedDictionary<string, CanonicalEntityRecordDto>(StringComparer.Ordinal);
        using Transaction tr = db.TransactionManager.StartTransaction();
        BlockTable bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        BlockTableRecord ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);
        foreach (ObjectId id in ms)
        {
            if (id.IsErased)
            {
                continue;
            }
            if (tr.GetObject(id, OpenMode.ForRead) is Entity entity)
            {
                CanonicalEntityRecordDto? rec = TrySerializeEntity(entity);
                if (rec is not null && !string.IsNullOrEmpty(rec.Handle))
                {
                    map[rec.Handle] = rec;
                }
            }
        }
        tr.Commit();
        return map;
    }

    public static UcsFrameDto CaptureActiveUcs()
    {
        var ed = Application.DocumentManager.MdiActiveDocument?.Editor;
        Matrix3d mat = ed?.CurrentUserCoordinateSystem ?? Matrix3d.Identity;
        CoordinateSystem3d cs = mat.CoordinateSystem3d;
        string? name = Application.GetSystemVariable("UCSNAME") as string;
        return new UcsFrameDto
        {
            Name = string.IsNullOrWhiteSpace(name) ? null : name,
            Origin = [cs.Origin.X, cs.Origin.Y, cs.Origin.Z],
            XAxis = [cs.Xaxis.X, cs.Xaxis.Y, cs.Xaxis.Z],
            YAxis = [cs.Yaxis.X, cs.Yaxis.Y, cs.Yaxis.Z],
        };
    }

    private static Point2Dto ToPoint2(Point3d p) => new() { X = p.X, Y = p.Y };

    private static Point3Dto? NonDefaultExtrusion(Vector3d normal)
    {
        if (Math.Abs(normal.X) <= 1e-12
            && Math.Abs(normal.Y) <= 1e-12
            && Math.Abs(normal.Z - 1.0) <= 1e-12)
        {
            return null;
        }
        return new Point3Dto { X = normal.X, Y = normal.Y, Z = normal.Z };
    }
}
