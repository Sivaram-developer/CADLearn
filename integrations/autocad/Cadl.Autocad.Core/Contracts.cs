// Licensed under the Apache License, Version 2.0.
// Mirror of CADLearn Rust versioned contracts (cadl-trace 1.0.0, cadl-bridge 1.0.0, cadl-analysis 1.1.0).
// Contains ZERO planning, motif mining, coaching, or AI logic.

using System.Collections.Generic;
using System.Text.Json.Serialization;

namespace Cadl.Autocad.Core;

public static class CadlContracts
{
    public const string TraceManifestSchemaId = "cadl.trace.manifest";
    public const string TraceManifestSchemaVersion = "1.0.0";
    public const string TraceEventSchemaId = "cadl.trace.event";
    public const string TraceEventSchemaVersion = "1.0.0";
    public const string BridgeJobSchemaId = "cadl.bridge.job";
    public const string BridgeJobSchemaVersion = "1.0.0";
    public const string BridgeReceiptSchemaId = "cadl.bridge.receipt";
    public const string BridgeReceiptSchemaVersion = "1.0.0";
    public const string GeometrySceneSchemaId = "cadl.analysis.geometry_scene";
    public const string GeometrySceneSchemaVersion = "1.1.0";

    /// <summary>
    /// Compile-time verified CLR target string matching Rust <c>HostClrTarget</c>.
    /// </summary>
    public static string CurrentHostClr =>
#if NET10_0_OR_GREATER
        "net10_windows";
#elif NET8_0
        "net8_windows";
#else
        "unknown";
#endif
}

public sealed class Point2Dto
{
    [JsonPropertyName("x")]
    public double X { get; init; }

    [JsonPropertyName("y")]
    public double Y { get; init; }
}

public sealed class Point3Dto
{
    [JsonPropertyName("x")]
    public double X { get; init; }

    [JsonPropertyName("y")]
    public double Y { get; init; }

    [JsonPropertyName("z")]
    public double Z { get; init; }
}

public sealed class VertexBulgeDto
{
    [JsonPropertyName("x")]
    public double X { get; init; }

    [JsonPropertyName("y")]
    public double Y { get; init; }

    [JsonPropertyName("bulge")]
    public double Bulge { get; init; }
}

public sealed class UcsFrameDto
{
    [JsonPropertyName("name")]
    public string? Name { get; init; }

    [JsonPropertyName("origin")]
    public double[] Origin { get; init; } = [0.0, 0.0, 0.0];

    [JsonPropertyName("x_axis")]
    public double[] XAxis { get; init; } = [1.0, 0.0, 0.0];

    [JsonPropertyName("y_axis")]
    public double[] YAxis { get; init; } = [0.0, 1.0, 0.0];
}

public sealed class CanonicalEntityRecordDto
{
    [JsonPropertyName("handle")]
    public string Handle { get; init; } = string.Empty;

    [JsonPropertyName("entity_type")]
    public string EntityType { get; init; } = string.Empty;

    [JsonPropertyName("layer")]
    public string Layer { get; init; } = "0";

    [JsonPropertyName("color_aci")]
    public short? ColorAci { get; init; }

    [JsonPropertyName("true_color")]
    public uint? TrueColor { get; init; }

    [JsonPropertyName("linetype")]
    public string? Linetype { get; init; }

    [JsonPropertyName("lineweight")]
    public int? Lineweight { get; init; }

    [JsonPropertyName("extrusion")]
    public Point3Dto? Extrusion { get; init; }

    [JsonPropertyName("center")]
    public Point2Dto? Center { get; init; }

    [JsonPropertyName("start")]
    public Point2Dto? Start { get; init; }

    [JsonPropertyName("end")]
    public Point2Dto? End { get; init; }

    [JsonPropertyName("radius")]
    public double? Radius { get; init; }

    [JsonPropertyName("text_value")]
    public string? TextValue { get; init; }

    [JsonPropertyName("block_name")]
    public string? BlockName { get; init; }

    [JsonPropertyName("detail")]
    public object? Detail { get; init; }
}

public sealed class TraceSessionManifestDto
{
    [JsonPropertyName("schema")]
    public string Schema { get; init; } = CadlContracts.TraceManifestSchemaId;

    [JsonPropertyName("schema_version")]
    public string SchemaVersion { get; init; } = CadlContracts.TraceManifestSchemaVersion;

    [JsonPropertyName("session_id")]
    public string SessionId { get; init; } = string.Empty;

    [JsonPropertyName("autocad_release")]
    public string AutocadRelease { get; init; } = string.Empty;

    [JsonPropertyName("host_clr")]
    public string HostClr { get; init; } = CadlContracts.CurrentHostClr;

    [JsonPropertyName("drawing_name")]
    public string DrawingName { get; init; } = string.Empty;

    [JsonPropertyName("drawing_sha256")]
    public string DrawingSha256 { get; init; } = string.Empty;

    [JsonPropertyName("units_insunits")]
    public int? UnitsInsunits { get; init; }

    [JsonPropertyName("keyframe_interval")]
    public uint KeyframeInterval { get; init; } = 25;

    [JsonPropertyName("events_file")]
    public string EventsFile { get; init; } = "events.jsonl";

    [JsonPropertyName("paired_log_file")]
    public string? PairedLogFile { get; init; }

    [JsonPropertyName("paired_log_sha256")]
    public string? PairedLogSha256 { get; init; }

    [JsonPropertyName("paired_dxf_file")]
    public string? PairedDxfFile { get; set; }

    [JsonPropertyName("paired_dxf_sha256")]
    public string? PairedDxfSha256 { get; set; }

    [JsonPropertyName("status")]
    public string Status { get; set; } = "recording";
}

public sealed class TraceEventEnvelopeDto
{
    [JsonPropertyName("schema")]
    public string Schema { get; init; } = CadlContracts.TraceEventSchemaId;

    [JsonPropertyName("schema_version")]
    public string SchemaVersion { get; init; } = CadlContracts.TraceEventSchemaVersion;

    [JsonPropertyName("session_id")]
    public string SessionId { get; init; } = string.Empty;

    [JsonPropertyName("seq")]
    public ulong Seq { get; init; }

    [JsonPropertyName("command_id")]
    public ulong? CommandId { get; init; }

    [JsonPropertyName("nest_depth")]
    public uint NestDepth { get; init; }

    [JsonPropertyName("ucs")]
    public UcsFrameDto? Ucs { get; init; }

    [JsonPropertyName("payload")]
    public object Payload { get; init; } = new { };
}

public sealed class PlanCommandStepDto
{
    [JsonPropertyName("step_id")]
    public string StepId { get; init; } = string.Empty;

    [JsonPropertyName("global_command")]
    public string GlobalCommand { get; init; } = string.Empty;

    [JsonPropertyName("inputs")]
    public List<string> Inputs { get; init; } = [];
}

public sealed class HeadlessJobDto
{
    [JsonPropertyName("schema")]
    public string Schema { get; init; } = CadlContracts.BridgeJobSchemaId;

    [JsonPropertyName("schema_version")]
    public string SchemaVersion { get; init; } = CadlContracts.BridgeJobSchemaVersion;

    [JsonPropertyName("job_id")]
    public string JobId { get; init; } = string.Empty;

    [JsonPropertyName("operation")]
    public string Operation { get; init; } = string.Empty;

    [JsonPropertyName("expected_host_clr")]
    public string ExpectedHostClr { get; init; } = string.Empty;

    [JsonPropertyName("worker_dll_path")]
    public string WorkerDllPath { get; init; } = string.Empty;

    [JsonPropertyName("worker_dll_sha256")]
    public string WorkerDllSha256 { get; init; } = string.Empty;

    [JsonPropertyName("working_copy_file")]
    public string WorkingCopyFile { get; init; } = string.Empty;

    [JsonPropertyName("input_drawing_sha256")]
    public string InputDrawingSha256 { get; init; } = string.Empty;

    [JsonPropertyName("output_file_name")]
    public string OutputFileName { get; init; } = string.Empty;

    [JsonPropertyName("timeout_secs")]
    public ulong TimeoutSecs { get; init; }

    [JsonPropertyName("steps")]
    public List<PlanCommandStepDto> Steps { get; init; } = [];
}

public sealed class BridgeErrorDetailDto
{
    [JsonPropertyName("code")]
    public string Code { get; init; } = string.Empty;

    [JsonPropertyName("message")]
    public string Message { get; init; } = string.Empty;
}

public sealed class JobReceiptDto
{
    [JsonPropertyName("schema")]
    public string Schema { get; init; } = CadlContracts.BridgeReceiptSchemaId;

    [JsonPropertyName("schema_version")]
    public string SchemaVersion { get; init; } = CadlContracts.BridgeReceiptSchemaVersion;

    [JsonPropertyName("job_id")]
    public string JobId { get; init; } = string.Empty;

    [JsonPropertyName("status")]
    public string Status { get; init; } = string.Empty;

    [JsonPropertyName("host_clr")]
    public string HostClr { get; init; } = CadlContracts.CurrentHostClr;

    [JsonPropertyName("autocad_version")]
    public string AutocadVersion { get; init; } = string.Empty;

    [JsonPropertyName("worker_dll_sha256")]
    public string WorkerDllSha256 { get; init; } = string.Empty;

    [JsonPropertyName("input_drawing_sha256")]
    public string InputDrawingSha256 { get; init; } = string.Empty;

    [JsonPropertyName("dbmod")]
    public int Dbmod { get; init; }

    [JsonPropertyName("output_file_name")]
    public string? OutputFileName { get; init; }

    [JsonPropertyName("output_sha256")]
    public string? OutputSha256 { get; init; }

    [JsonPropertyName("step_deltas_file")]
    public string? StepDeltasFile { get; init; }

    [JsonPropertyName("diagnostics")]
    public List<string> Diagnostics { get; init; } = [];

    [JsonPropertyName("error")]
    public BridgeErrorDetailDto? Error { get; init; }
}
