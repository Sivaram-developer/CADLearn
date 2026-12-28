// Licensed under the Apache License, Version 2.0.
// Headless accoreconsole.exe command entry point using atomic claim -> receipt protocol.

using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Text.Json;
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.ApplicationServices.Core;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.Runtime;

namespace Cadl.Autocad.Core;

public sealed class HeadlessJobRunner
{
    private static readonly HashSet<string> ReservedDeviceNames = new(StringComparer.OrdinalIgnoreCase)
    {
        "CON", "PRN", "AUX", "NUL",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    };

    private static readonly char[] InvalidFileNameChars = Path.GetInvalidFileNameChars();

    [CommandMethod("CADL_RUN_JOB", CommandFlags.Session)]
    public void RunJob()
    {
        string? jobDir = Environment.GetEnvironmentVariable("CADL_JOB_DIR");
        if (string.IsNullOrWhiteSpace(jobDir) || !Directory.Exists(jobDir))
        {
            return;
        }

        HeadlessJobDto? job = null;
        string? recoveredJobId = null;
        string workerDllPath = Assembly.GetExecutingAssembly().Location;
        string workerSha = File.Exists(workerDllPath)
            ? AtomicProtocol.Sha256FileHex(workerDllPath)
            : new string('0', 64);

        try
        {
            job = AtomicProtocol.ClaimJob(jobDir, out recoveredJobId);
            if (!string.Equals(job.Schema, CadlContracts.BridgeJobSchemaId, StringComparison.Ordinal))
            {
                throw new InvalidDataException(
                    $"Unsupported job schema '{job.Schema}'; expected '{CadlContracts.BridgeJobSchemaId}'.");
            }
            if (job.SchemaVersion?.StartsWith("1.", StringComparison.Ordinal) != true)
            {
                throw new InvalidDataException(
                    $"Unsupported job schema_version '{job.SchemaVersion}'; expected '1.x'.");
            }
            string safeWorkingCopy = ValidateSafeFileName(job.WorkingCopyFile, "working_copy_file");
            string safeOutputFile = ValidateSafeFileName(job.OutputFileName, "output_file_name");

            string acadVersion = Application.GetSystemVariable("ACADVER")?.ToString() ?? "unknown";

            if (!string.Equals(job.ExpectedHostClr, CadlContracts.CurrentHostClr, StringComparison.Ordinal))
            {
                throw new InvalidOperationException(
                    $"Host CLR mismatch: expected '{job.ExpectedHostClr}', running '{CadlContracts.CurrentHostClr}'.");
            }
            if (!string.Equals(job.WorkerDllSha256, workerSha, StringComparison.OrdinalIgnoreCase))
            {
                throw new InvalidOperationException(
                    $"Worker DLL SHA-256 mismatch: expected '{job.WorkerDllSha256}', actual '{workerSha}'.");
            }

            string workingCopyPath = Path.Combine(jobDir, safeWorkingCopy);
            string inputSha = AtomicProtocol.Sha256FileHex(workingCopyPath);
            if (!string.Equals(job.InputDrawingSha256, inputSha, StringComparison.OrdinalIgnoreCase))
            {
                throw new InvalidOperationException(
                    $"Input drawing SHA-256 mismatch: expected '{job.InputDrawingSha256}', actual '{inputSha}'.");
            }

            Document doc = Application.DocumentManager.MdiActiveDocument
                ?? throw new InvalidOperationException("No active document inside accoreconsole.exe.");
            string outputPath = Path.Combine(jobDir, safeOutputFile);
            string? stepDeltasFile = null;
            List<string> diagnostics = [];

            switch (job.Operation)
            {
                case "extract_scene":
                {
                    byte[] bytes = ExtractEnrichedSceneJson(doc.Database, acadVersion);
                    AtomicProtocol.WriteSyncedBytes(outputPath, bytes);
                    break;
                }

                case "convert_dwg_to_dxf":
                {
                    doc.Database.DxfOut(outputPath, 16, DwgVersion.AC1032);
                    break;
                }

                case "execute_plan_steps":
                {
                    using DocumentLock _docLock = doc.LockDocument();
                    PlanStepExecutionResult res =
                        PlanStepExecutor.Execute(doc.Database, jobDir, job.Steps, outputPath);
                    stepDeltasFile = res.StepDeltasFile;
                    diagnostics = res.Diagnostics;
                    break;
                }

                default:
                    throw new NotSupportedException($"Unsupported headless operation '{job.Operation}'.");
            }

            string outputSha = AtomicProtocol.Sha256FileHex(outputPath);
            int finalDbmod = Convert.ToInt32(Application.GetSystemVariable("DBMOD") ?? 0);
            AtomicProtocol.WriteReceipt(jobDir, new JobReceiptDto
            {
                JobId = job.JobId,
                Status = "done",
                HostClr = CadlContracts.CurrentHostClr,
                AutocadVersion = acadVersion,
                WorkerDllSha256 = workerSha,
                InputDrawingSha256 = inputSha,
                Dbmod = finalDbmod,
                OutputFileName = safeOutputFile,
                OutputSha256 = outputSha,
                StepDeltasFile = stepDeltasFile,
                Diagnostics = diagnostics,
            });
        }
        catch (System.Exception ex)
        {
            string message = $"\n[CADL_ERROR] {ex.GetType().Name}: {ex.Message}\n";
            Application.DocumentManager.MdiActiveDocument?.Editor.WriteMessage(message);
            Console.Error.WriteLine(message.Trim());
            string? failureJobId = job is not null && !string.IsNullOrWhiteSpace(job.JobId)
                ? job.JobId
                : recoveredJobId;
            if (string.IsNullOrWhiteSpace(failureJobId))
            {
                return;
            }
            try
            {
                AtomicProtocol.WriteReceipt(jobDir, new JobReceiptDto
                {
                    JobId = failureJobId,
                    Status = "failed",
                    HostClr = CadlContracts.CurrentHostClr,
                    AutocadVersion = Application.GetSystemVariable("ACADVER")?.ToString() ?? "unknown",
                    WorkerDllSha256 = workerSha,
                    InputDrawingSha256 = job?.InputDrawingSha256 ?? string.Empty,
                    Dbmod = Convert.ToInt32(Application.GetSystemVariable("DBMOD") ?? 0),
                    StepDeltasFile = File.Exists(Path.Combine(jobDir, "step_deltas.jsonl"))
                        ? "step_deltas.jsonl"
                        : null,
                    Error = new BridgeErrorDetailDto
                    {
                        Code = "WORKER_EXCEPTION",
                        Message = ex.Message,
                    },
                });
            }
            catch (System.Exception recEx)
            {
                string recMsg = $"\n[CADL_RECEIPT_ERROR] {recEx.GetType().Name}: {recEx.Message}\n";
                Application.DocumentManager.MdiActiveDocument?.Editor.WriteMessage(recMsg);
                Console.Error.WriteLine(recMsg.Trim());
            }
        }
    }

    private static byte[] ExtractEnrichedSceneJson(Database db, string acadVersion)
    {
        var layerCounts = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var insertCounts = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);
        var sceneEntities = new List<Dictionary<string, object?>>();

        using Transaction tr = db.TransactionManager.StartTransaction();
        var bt = (BlockTable)tr.GetObject(db.BlockTableId, OpenMode.ForRead);
        var ms = (BlockTableRecord)tr.GetObject(bt[BlockTableRecord.ModelSpace], OpenMode.ForRead);

        var sortedEntities = new SortedDictionary<string, Entity>(StringComparer.Ordinal);
        foreach (ObjectId id in ms)
        {
            if (id.IsErased) continue;
            if (tr.GetObject(id, OpenMode.ForRead) is Entity ent)
            {
                string h = ent.Handle.ToString().ToUpperInvariant();
                if (!string.IsNullOrEmpty(h))
                {
                    sortedEntities[h] = ent;
                }
            }
        }

        foreach ((string _, Entity ent) in sortedEntities)
        {
            CanonicalEntityRecordDto? e = CanonicalSerializer.TrySerializeEntity(ent);
            if (e is null) continue;

            layerCounts[e.Layer] = layerCounts.TryGetValue(e.Layer, out int lc) ? lc + 1 : 1;
            if (!string.IsNullOrEmpty(e.BlockName))
            {
                insertCounts[e.BlockName] = insertCounts.TryGetValue(e.BlockName, out int ic) ? ic + 1 : 1;
            }

            object? bbox = TryExtractBbox2d(ent);
            double? length = TryExtractLength(ent);
            double? area = TryExtractArea(ent);
            object? detail = e.Detail ?? TryExtractExtraDetail(ent);

            sceneEntities.Add(new Dictionary<string, object?>
            {
                ["handle"] = e.Handle,
                ["entity_type"] = e.EntityType,
                ["layer"] = e.Layer,
                ["origin"] = "dxf_stored",
                ["bbox_2d"] = bbox,
                ["center"] = e.Center,
                ["start"] = e.Start,
                ["end"] = e.End,
                ["radius"] = e.Radius,
                ["length"] = length,
                ["area"] = area,
                ["text_value"] = e.TextValue,
                ["block_name"] = e.BlockName,
                ["color_aci"] = e.ColorAci,
                ["true_color"] = e.TrueColor,
                ["linetype"] = e.Linetype,
                ["lineweight"] = e.Lineweight,
                ["extrusion"] = e.Extrusion,
                ["detail"] = detail,
            });
        }

        // Layer table sorted deterministically by name.
        var lt = (LayerTable)tr.GetObject(db.LayerTableId, OpenMode.ForRead);
        var ltt = (LinetypeTable)tr.GetObject(db.LinetypeTableId, OpenMode.ForRead);
        var layersMap = new SortedDictionary<string, object>(StringComparer.Ordinal);
        foreach (ObjectId lid in lt)
        {
            if (lid.IsErased) continue;
            var rec = (LayerTableRecord)tr.GetObject(lid, OpenMode.ForRead);
            string ltName = ltt.Has(rec.LinetypeObjectId)
                ? ((LinetypeTableRecord)tr.GetObject(rec.LinetypeObjectId, OpenMode.ForRead)).Name
                : "Continuous";
            int count = layerCounts.TryGetValue(rec.Name, out int c) ? c : 0;
            layersMap[rec.Name] = new Dictionary<string, object?>
            {
                ["name"] = rec.Name,
                ["entity_count"] = count,
                ["off"] = rec.IsOff,
                ["frozen"] = rec.IsFrozen,
                ["color_raw"] = (int)rec.Color.ColorIndex,
                ["linetype"] = ltName,
                ["lineweight"] = rec.LineWeight == LineWeight.ByLineWeightDefault ? -3 : (int)rec.LineWeight,
            };
        }

        // Block table sorted deterministically by name.
        var blocksMap = new SortedDictionary<string, object>(StringComparer.Ordinal);
        foreach (ObjectId bid in bt)
        {
            if (bid.IsErased) continue;
            var btr = (BlockTableRecord)tr.GetObject(bid, OpenMode.ForRead);
            int entCount = 0;
            foreach (ObjectId childId in btr)
            {
                if (!childId.IsErased) entCount++;
            }
            int insCount = insertCounts.TryGetValue(btr.Name, out int ic) ? ic : 0;
            blocksMap[btr.Name] = new Dictionary<string, object?>
            {
                ["name"] = btr.Name,
                ["entity_count"] = entCount,
                ["insert_count"] = insCount,
            };
        }

        tr.Commit();

        int insunits = Convert.ToInt32(Application.GetSystemVariable("INSUNITS") ?? 0);
        int measurement = Convert.ToInt32(Application.GetSystemVariable("MEASUREMENT") ?? 0);
        double dimlfac = Convert.ToDouble(Application.GetSystemVariable("DIMLFAC") ?? 1.0);
        object unitsObj = BuildUnitsDto(insunits, measurement);
        var diagnostics = new List<object>();
        if (unitsObj is Dictionary<string, object?> uDict
            && Equals(uDict.GetValueOrDefault("status"), "conflicting")
            && uDict.GetValueOrDefault("note") is string note)
        {
            diagnostics.Add(new { severity = "warning", code = "UNITS_HEADER_CONFLICT", message = note });
        }

        var scene = new Dictionary<string, object?>
        {
            ["schema"] = CadlContracts.GeometrySceneSchemaId,
            ["schema_version"] = CadlContracts.GeometrySceneSchemaVersion,
            ["backend"] = "autocad_core_console",
            ["source"] = null,
            ["acadver"] = acadVersion,
            ["dimlfac"] = double.IsFinite(dimlfac) ? dimlfac : null,
            ["units"] = unitsObj,
            ["layers"] = new List<object>(layersMap.Values),
            ["entities"] = sceneEntities,
            ["blocks"] = new List<object>(blocksMap.Values),
            ["unsupported_entities"] = new Dictionary<string, int>(),
            ["diagnostics"] = diagnostics,
        };
        return JsonSerializer.SerializeToUtf8Bytes(scene, AtomicProtocol.PrettyJsonOptions);
    }

    private static object BuildUnitsDto(int insunits, int measurement)
    {
        if (insunits == 0)
        {
            return new Dictionary<string, object?>
            {
                ["status"] = "unknown",
                ["reason"] = "INSUNITS is 0 (unitless or unspecified).",
            };
        }
        string name = insunits switch
        {
            1 => "inches",
            2 => "feet",
            3 => "miles",
            4 => "millimeters",
            5 => "centimeters",
            6 => "meters",
            7 => "kilometers",
            8 => "microinches",
            9 => "mils",
            10 => "yards",
            14 => "decimeters",
            _ => $"insunits_{insunits}",
        };
        bool insIsImperial = insunits is 1 or 2 or 3 or 8 or 9 or 10;
        bool insIsMetric = insunits is 4 or 5 or 6 or 7 or 14;
        if ((insIsMetric && measurement == 0) || (insIsImperial && measurement == 1))
        {
            string measLabel = measurement == 1 ? "metric" : "imperial";
            return new Dictionary<string, object?>
            {
                ["status"] = "conflicting",
                ["insunits_code"] = insunits,
                ["measurement_code"] = measurement,
                ["note"] = $"$INSUNITS = {insunits} ({name}) conflicts with $MEASUREMENT = {measurement} ({measLabel}).",
            };
        }
        return new Dictionary<string, object?>
        {
            ["status"] = "known",
            ["insunits_code"] = insunits,
            ["unit_name"] = name,
        };
    }

    private static object? TryExtractBbox2d(Entity ent)
    {
        try
        {
            if (ent is Xline or Ray) return null;
            Extents3d ext = ent.GeometricExtents;
            if (!double.IsFinite(ext.MinPoint.X) || !double.IsFinite(ext.MinPoint.Y)
                || !double.IsFinite(ext.MaxPoint.X) || !double.IsFinite(ext.MaxPoint.Y))
            {
                return null;
            }
            return new Dictionary<string, double>
            {
                ["min_x"] = ext.MinPoint.X,
                ["min_y"] = ext.MinPoint.Y,
                ["max_x"] = Math.Max(ext.MinPoint.X, ext.MaxPoint.X),
                ["max_y"] = Math.Max(ext.MinPoint.Y, ext.MaxPoint.Y),
            };
        }
        catch
        {
            return null;
        }
    }

    private static double? TryExtractLength(Entity ent)
    {
        try
        {
            if (ent is Xline or Ray) return null;
            if (ent is Curve c)
            {
                double len = c.GetDistanceAtParameter(c.EndParam) - c.GetDistanceAtParameter(c.StartParam);
                return double.IsFinite(len) && len >= 0.0 ? len : null;
            }
            return null;
        }
        catch
        {
            return null;
        }
    }

    private static double? TryExtractArea(Entity ent)
    {
        try
        {
            if (ent is Hatch h)
            {
                double a = h.Area;
                return double.IsFinite(a) && a >= 0.0 ? a : null;
            }
            if (ent is Curve c && c.Closed && ent is not Line)
            {
                double a = c.Area;
                return double.IsFinite(a) && a >= 0.0 ? a : null;
            }
            return null;
        }
        catch
        {
            return null;
        }
    }

    private static object? TryExtractExtraDetail(Entity ent)
    {
        if (ent is RotatedDimension rdim)
        {
            return new
            {
                detail_kind = "dimension_anchors",
                dim_type = 0,
                def_point = new { x = rdim.DimLinePoint.X, y = rdim.DimLinePoint.Y, z = rdim.DimLinePoint.Z },
                text_midpoint = new { x = rdim.TextPosition.X, y = rdim.TextPosition.Y, z = rdim.TextPosition.Z },
                first_point = new { x = rdim.XLine1Point.X, y = rdim.XLine1Point.Y },
                second_point = new { x = rdim.XLine2Point.X, y = rdim.XLine2Point.Y },
                rotation_deg = rdim.Rotation * (180.0 / Math.PI),
                measurement = double.IsFinite(rdim.Measurement) ? (double?)rdim.Measurement : null,
                text_override = string.IsNullOrEmpty(rdim.DimensionText) ? null : rdim.DimensionText,
            };
        }
        if (ent is AlignedDimension adim)
        {
            return new
            {
                detail_kind = "dimension_anchors",
                dim_type = 1,
                def_point = new { x = adim.DimLinePoint.X, y = adim.DimLinePoint.Y, z = adim.DimLinePoint.Z },
                text_midpoint = new { x = adim.TextPosition.X, y = adim.TextPosition.Y, z = adim.TextPosition.Z },
                first_point = new { x = adim.XLine1Point.X, y = adim.XLine1Point.Y },
                second_point = new { x = adim.XLine2Point.X, y = adim.XLine2Point.Y },
                measurement = double.IsFinite(adim.Measurement) ? (double?)adim.Measurement : null,
                text_override = string.IsNullOrEmpty(adim.DimensionText) ? null : adim.DimensionText,
            };
        }
        if (ent is Hatch h)
        {
            return new
            {
                detail_kind = "hatch_loops",
                pattern_name = h.PatternName ?? string.Empty,
                solid = h.IsSolidFill,
                associative = h.Associative,
                pattern_scale = double.IsFinite(h.PatternScale) ? (double?)h.PatternScale : null,
                pattern_angle_deg = double.IsFinite(h.PatternAngle) ? (double?)(h.PatternAngle * (180.0 / Math.PI)) : null,
                loops = Array.Empty<object>(),
            };
        }
        return null;
    }

    private static string ValidateSafeFileName(string? name, string fieldName)
    {
        if (string.IsNullOrWhiteSpace(name))
        {
            throw new InvalidDataException($"Job field '{fieldName}' must be a non-empty file name.");
        }
        if (name.Contains('/') || name.Contains('\\') || name.Contains(':') || name.Contains("..")
            || name.EndsWith('.') || name.EndsWith(' ')
            || name.IndexOfAny(InvalidFileNameChars) >= 0)
        {
            throw new InvalidDataException($"Job field '{fieldName}' contains disallowed path characters: '{name}'.");
        }
        int dot = name.IndexOf('.');
        string stem = dot >= 0 ? name[..dot] : name;
        if (ReservedDeviceNames.Contains(stem))
        {
            throw new InvalidDataException($"Job field '{fieldName}' uses a reserved Windows device name: '{name}'.");
        }
        return name;
    }
}
