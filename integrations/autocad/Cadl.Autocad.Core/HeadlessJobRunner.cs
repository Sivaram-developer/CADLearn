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
