using System.Text.Json.Serialization;

namespace CADLearn.AutoCad;

/// <summary>
/// Read-only Guided Coach plan contract matching <c>cadl.coach.plan</c> (1.0.0).
/// </summary>
public sealed record CoachPlan(
    [property: JsonPropertyName("schema")] string Schema,
    [property: JsonPropertyName("schema_version")] string SchemaVersion,
    [property: JsonPropertyName("title")] string Title,
    [property: JsonPropertyName("cad_family")] string CadFamily,
    [property: JsonPropertyName("read_only")] bool ReadOnly,
    [property: JsonPropertyName("steps")] IReadOnlyList<CoachStep> Steps
);

/// <summary>
/// Single step entry inside a <see cref="CoachPlan"/>.
/// </summary>
public sealed record CoachStep(
    [property: JsonPropertyName("step_index")] int StepIndex,
    [property: JsonPropertyName("step_id")] string StepId,
    [property: JsonPropertyName("command")] string Command,
    [property: JsonPropertyName("summary")] string Summary,
    [property: JsonPropertyName("match_status")] string MatchStatus,
    [property: JsonPropertyName("source_line_start")] int SourceLineStart,
    [property: JsonPropertyName("source_line_end")] int SourceLineEnd,
    [property: JsonPropertyName("caveat")] string? Caveat
);

/// <summary>
/// Normalized host event serialized as NDJSON matching <c>cadl.coach.event</c> (1.0.0).
/// </summary>
public sealed record LiveCadEvent(
    [property: JsonPropertyName("event")] string Event,
    [property: JsonPropertyName("command")] string? Command = null,
    [property: JsonPropertyName("entity_type")] string? EntityType = null,
    [property: JsonPropertyName("handle")] string? Handle = null,
    [property: JsonPropertyName("layer")] string? Layer = null,
    [property: JsonPropertyName("timestamp_ms")] long? TimestampMs = null
);

/// <summary>
/// Coaching feedback returned by <c>cadl coach-stdio</c> matching <c>cadl.coach.feedback</c> (1.0.0).
/// </summary>
public sealed record CoachFeedback(
    [property: JsonPropertyName("schema")] string Schema,
    [property: JsonPropertyName("schema_version")] string SchemaVersion,
    [property: JsonPropertyName("event_index")] int EventIndex,
    [property: JsonPropertyName("current_step_index")] int CurrentStepIndex,
    [property: JsonPropertyName("total_steps")] int TotalSteps,
    [property: JsonPropertyName("expected_command")] string? ExpectedCommand,
    [property: JsonPropertyName("observed_command")] string? ObservedCommand,
    [property: JsonPropertyName("state")] string State,
    [property: JsonPropertyName("message")] string Message,
    [property: JsonPropertyName("read_only")] bool ReadOnly,
    [property: JsonPropertyName("observed_handles")] IReadOnlyList<string>? ObservedHandles
);
