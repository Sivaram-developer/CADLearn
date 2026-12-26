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
    [CommandMethod("CADL_RUN_JOB", CommandFlags.Session)]
    public void RunJob()
    {
        string? jobDir = Environment.GetEnvironmentVariable("CADL_JOB_DIR");
        if (string.IsNullOrWhiteSpace(jobDir) || !Directory.Exists(jobDir))
        {
            return;
        }

        HeadlessJobDto? job = null;
        string workerDllPath = Assembly.GetExecutingAssembly().Location;
        string workerSha = File.Exists(workerDllPath)
            ? AtomicProtocol.Sha256FileHex(workerDllPath)
            : new string('0', 64);

        try
        {
            job = AtomicProtocol.ClaimJob(jobDir);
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

            string workingCopyPath = Path.Combine(jobDir, job.WorkingCopyFile);
            string inputSha = AtomicProtocol.Sha256FileHex(workingCopyPath);
            if (!string.Equals(job.InputDrawingSha256, inputSha, StringComparison.OrdinalIgnoreCase))
            {
                throw new InvalidOperationException(
                    $"Input drawing SHA-256 mismatch: expected '{job.InputDrawingSha256}', actual '{inputSha}'.");
            }

            Document doc = Application.DocumentManager.MdiActiveDocument
                ?? throw new InvalidOperationException("No active document inside accoreconsole.exe.");
            string outputPath = Path.Combine(jobDir, job.OutputFileName);
            string? stepDeltasFile = null;
            List<string> diagnostics = [];

            switch (job.Operation)
            {
                case "extract_scene":
                {
                    SortedDictionary<string, CanonicalEntityRecordDto> entities =
                        CanonicalSerializer.SnapshotModelSpace(doc.Database);
                    var sceneEntities = new List<Dictionary<string, object?>>(entities.Count);
                    foreach (CanonicalEntityRecordDto e in entities.Values)
                    {
                        sceneEntities.Add(new Dictionary<string, object?>
                        {
                            ["handle"] = e.Handle,
                            ["entity_type"] = e.EntityType,
                            ["layer"] = e.Layer,
                            ["origin"] = "dxf_stored",
                            ["bbox_2d"] = null,
                            ["center"] = e.Center,
                            ["start"] = e.Start,
                            ["end"] = e.End,
                            ["radius"] = e.Radius,
                            ["length"] = null,
                            ["area"] = null,
                            ["text_value"] = e.TextValue,
                            ["block_name"] = e.BlockName,
                            ["color_aci"] = e.ColorAci,
                            ["true_color"] = e.TrueColor,
                            ["linetype"] = e.Linetype,
                            ["lineweight"] = e.Lineweight,
                            ["extrusion"] = e.Extrusion,
                            ["detail"] = e.Detail,
                        });
                    }
                    int insunits = Convert.ToInt32(Application.GetSystemVariable("INSUNITS") ?? 0);
                    object unitsObj = insunits > 0
                        ? new { status = "known", insunits_code = insunits, unit_name = $"insunits_{insunits}" }
                        : new { status = "unknown", reason = "INSUNITS is 0 (unitless or unspecified)." };
                    var scene = new Dictionary<string, object?>
                    {
                        ["schema"] = CadlContracts.GeometrySceneSchemaId,
                        ["schema_version"] = CadlContracts.GeometrySceneSchemaVersion,
                        ["backend"] = "autocad_core_console",
                        ["source"] = null,
                        ["acadver"] = acadVersion,
                        ["units"] = unitsObj,
                        ["layers"] = Array.Empty<object>(),
                        ["entities"] = sceneEntities,
                        ["blocks"] = Array.Empty<object>(),
                        ["unsupported_entities"] = new Dictionary<string, int>(),
                        ["diagnostics"] = Array.Empty<object>(),
                    };
                    byte[] bytes = JsonSerializer.SerializeToUtf8Bytes(scene, AtomicProtocol.PrettyJsonOptions);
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
                OutputFileName = job.OutputFileName,
                OutputSha256 = outputSha,
                StepDeltasFile = stepDeltasFile,
                Diagnostics = diagnostics,
            });
        }
        catch (System.Exception ex)
        {
            Application.DocumentManager.MdiActiveDocument?.Editor
                .WriteMessage($"\n[CADL_ERROR] {ex.GetType().Name}: {ex.Message}\n");
            if (job is null)
            {
                return;
            }
            try
            {
                AtomicProtocol.WriteReceipt(jobDir, new JobReceiptDto
                {
                    JobId = job.JobId,
                    Status = "failed",
                    HostClr = CadlContracts.CurrentHostClr,
                    AutocadVersion = Application.GetSystemVariable("ACADVER")?.ToString() ?? "unknown",
                    WorkerDllSha256 = workerSha,
                    InputDrawingSha256 = job.InputDrawingSha256,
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
                Application.DocumentManager.MdiActiveDocument?.Editor
                    .WriteMessage($"\n[CADL_RECEIPT_ERROR] {recEx.GetType().Name}: {recEx.Message}\n");
            }
        }
    }
}
