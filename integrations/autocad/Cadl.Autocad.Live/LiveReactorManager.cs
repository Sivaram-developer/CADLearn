// Licensed under the Apache License, Version 2.0.
// Passive AutoCAD reactor manager for live human interaction observation.
// Strictly read-only: zero canvas mutation, zero focus stealing, zero synthetic keystrokes, zero AI/planning logic.

using System;
using System.Collections.Generic;
using System.IO;
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.DatabaseServices;
using Autodesk.AutoCAD.EditorInput;
using Cadl.Autocad.Core;
using CoreApp = Autodesk.AutoCAD.ApplicationServices.Core.Application;

namespace Cadl.Autocad.Live;

public sealed class LiveReactorManager : IDisposable
{
    private static readonly HashSet<string> ObserverCommands = new(StringComparer.OrdinalIgnoreCase)
    {
        "CADL_RECORD_START",
        "CADL_RECORD_STOP",
        "CADL_RECORD_PAUSE",
        "CADL_RECORD_RESUME",
        "CADL_RECORD_MARK_STAGE",
    };

    private static readonly HashSet<string> TrackedSysVars = new(StringComparer.OrdinalIgnoreCase)
    {
        "UCSORG", "UCSXDIR", "UCSYDIR", "UCSNAME",
        "CLAYER", "CECOLOR", "CELTYPE",
        "OSMODE", "ORTHOMODE", "POLARMODE",
        "FILLETRAD", "CHAMFERA", "CHAMFERB", "OFFSETDIST",
    };

    private readonly Document _doc;
    private readonly string _sessionDir;
    private readonly string _eventsPath;
    private readonly TraceSessionManifestDto _manifest;
    private readonly Action? _onDocumentClosed;
    private readonly Dictionary<string, CanonicalEntityRecordDto> _beforeSnapshots = new(StringComparer.Ordinal);
    private readonly Stack<ulong> _commandStack = new();

    private ulong _nextSeq;
    private ulong _nextCommandId = 1;
    private ulong _completedCommands;
    private bool _paused;
    private bool _disposed;

    public string SessionDir => _sessionDir;
    public TraceSessionManifestDto Manifest => _manifest;

    public LiveReactorManager(
        Document doc,
        string sessionDir,
        uint keyframeInterval = 25,
        Action? onDocumentClosed = null)
    {
        _doc = doc;
        _sessionDir = sessionDir;
        _onDocumentClosed = onDocumentClosed;
        Directory.CreateDirectory(sessionDir);
        _eventsPath = Path.Combine(sessionDir, "events.jsonl");

        string sessionId = $"sess_{Guid.NewGuid():N}";
        string drawingName = Path.GetFileName(doc.Name);
        if (string.IsNullOrWhiteSpace(drawingName))
        {
            drawingName = "untitled.dwg";
        }
        string drawingSha = File.Exists(doc.Name)
            ? AtomicProtocol.Sha256FileHex(doc.Name)
            : new string('0', 64);

        _manifest = new TraceSessionManifestDto
        {
            SessionId = sessionId,
            AutocadRelease = CoreApp.GetSystemVariable("ACADVER")?.ToString() ?? "unknown",
            HostClr = CadlContracts.CurrentHostClr,
            DrawingName = drawingName,
            DrawingSha256 = drawingSha,
            UnitsInsunits = TryReadIntSysVar("INSUNITS"),
            KeyframeInterval = keyframeInterval,
            EventsFile = "events.jsonl",
            Status = "recording",
        };

        WriteManifest();
        EmitEvent(null, new
        {
            event_kind = "session_start",
            manifest = _manifest,
            initial_sysvars = CaptureTrackedSysVars(),
        });
        EmitKeyframe();
        AttachReactors();
    }

    public void MarkStage(string label)
    {
        EmitEvent(CurrentCommandId(), new
        {
            event_kind = "stage_marker",
            label,
        });
    }

    public void SetPaused(bool paused)
    {
        _paused = paused;
        _manifest.Status = paused ? "paused" : "recording";
        WriteManifest();
        EmitEvent(null, new
        {
            event_kind = "recording_state_changed",
            status = _manifest.Status,
        });
    }

    public void Stop(bool exportPairedDxf)
    {
        if (_disposed)
        {
            return;
        }
        try
        {
            DetachReactors();
            EmitKeyframe();

            if (exportPairedDxf)
            {
                string dxfPath = Path.Combine(_sessionDir, "drawing.dxf");
                _doc.Database.DxfOut(dxfPath, 16, DwgVersion.AC1032);
                if (File.Exists(dxfPath))
                {
                    _manifest.PairedDxfFile = "drawing.dxf";
                    _manifest.PairedDxfSha256 = AtomicProtocol.Sha256FileHex(dxfPath);
                }
            }

            _manifest.Status = "completed";
            WriteManifest();
            EmitEvent(null, new
            {
                event_kind = "session_end",
                final_command_count = _completedCommands,
                status = "completed",
            }, flushToDisk: true);
        }
        finally
        {
            DetachReactors();
            _disposed = true;
        }
    }

    public void Dispose()
    {
        if (!_disposed)
        {
            try
            {
                DetachReactors();
            }
            finally
            {
                _disposed = true;
            }
        }
    }

    private void AttachReactors()
    {
        _doc.CommandWillStart += OnCommandWillStart;
        _doc.CommandEnded += OnCommandEnded;
        _doc.CommandCancelled += OnCommandCancelled;
        _doc.CommandFailed += OnCommandFailed;

        _doc.Database.ObjectOpenedForModify += OnObjectOpenedForModify;
        _doc.Database.ObjectAppended += OnObjectAppended;
        _doc.Database.ObjectModified += OnObjectModified;
        _doc.Database.ObjectErased += OnObjectErased;
        _doc.Database.ObjectReappended += OnObjectReappended;

        _doc.Editor.PromptedForPoint += OnPromptedForPoint;
        _doc.Editor.PromptedForEntity += OnPromptedForEntity;
        _doc.Editor.PromptedForSelection += OnPromptedForSelection;

        CoreApp.SystemVariableChanged += OnSystemVariableChanged;
        CoreApp.DocumentManager.DocumentToBeDestroyed += OnDocumentToBeDestroyed;
    }

    private void DetachReactors()
    {
        _doc.CommandWillStart -= OnCommandWillStart;
        _doc.CommandEnded -= OnCommandEnded;
        _doc.CommandCancelled -= OnCommandCancelled;
        _doc.CommandFailed -= OnCommandFailed;

        _doc.Database.ObjectOpenedForModify -= OnObjectOpenedForModify;
        _doc.Database.ObjectAppended -= OnObjectAppended;
        _doc.Database.ObjectModified -= OnObjectModified;
        _doc.Database.ObjectErased -= OnObjectErased;
        _doc.Database.ObjectReappended -= OnObjectReappended;

        _doc.Editor.PromptedForPoint -= OnPromptedForPoint;
        _doc.Editor.PromptedForEntity -= OnPromptedForEntity;
        _doc.Editor.PromptedForSelection -= OnPromptedForSelection;

        CoreApp.SystemVariableChanged -= OnSystemVariableChanged;
        CoreApp.DocumentManager.DocumentToBeDestroyed -= OnDocumentToBeDestroyed;
    }

    private void OnDocumentToBeDestroyed(object sender, DocumentCollectionEventArgs e)
    {
        if (!ReferenceEquals(e.Document, _doc) || _disposed)
        {
            return;
        }
        try
        {
            Stop(exportPairedDxf: false);
        }
        catch (Exception ex)
        {
            System.Diagnostics.Trace.TraceError($"[CADL] Stop failed on document close: {ex.Message}");
            try { _doc.Editor?.WriteMessage($"\n[CADL] Warning: failed to finalize recording cleanly: {ex.Message}"); } catch { }
            Dispose();
        }
        finally
        {
            _onDocumentClosed?.Invoke();
        }
    }

    private static bool IsObserverCommand(string? globalName)
    {
        if (string.IsNullOrWhiteSpace(globalName)) return false;
        return ObserverCommands.Contains(globalName.TrimStart('_', '.'));
    }

    private void OnCommandWillStart(object sender, CommandEventArgs e)
    {
        if (_paused || IsObserverCommand(e.GlobalCommandName)) return;
        ulong cid = _nextCommandId++;
        _commandStack.Push(cid);
        EmitEvent(cid, new
        {
            event_kind = "command_lifecycle",
            phase = "will_start",
            global_name = e.GlobalCommandName ?? string.Empty,
        });
    }

    private void OnCommandEnded(object sender, CommandEventArgs e)
    {
        if (_paused || IsObserverCommand(e.GlobalCommandName)) return;
        ulong? cid = _commandStack.Count > 0 ? _commandStack.Pop() : null;
        _completedCommands++;
        if (_commandStack.Count == 0)
        {
            _beforeSnapshots.Clear();
        }
        EmitEvent(cid, new
        {
            event_kind = "command_lifecycle",
            phase = "ended",
            global_name = e.GlobalCommandName ?? string.Empty,
        });
        if (_manifest.KeyframeInterval > 0 && _completedCommands % _manifest.KeyframeInterval == 0)
        {
            EmitKeyframe();
        }
    }

    private void OnCommandCancelled(object sender, CommandEventArgs e)
    {
        if (_paused || IsObserverCommand(e.GlobalCommandName)) return;
        ulong? cid = _commandStack.Count > 0 ? _commandStack.Pop() : null;
        if (_commandStack.Count == 0)
        {
            _beforeSnapshots.Clear();
        }
        EmitEvent(cid, new
        {
            event_kind = "command_lifecycle",
            phase = "cancelled",
            global_name = e.GlobalCommandName ?? string.Empty,
        });
    }

    private void OnCommandFailed(object sender, CommandEventArgs e)
    {
        if (_paused || IsObserverCommand(e.GlobalCommandName)) return;
        ulong? cid = _commandStack.Count > 0 ? _commandStack.Pop() : null;
        if (_commandStack.Count == 0)
        {
            _beforeSnapshots.Clear();
        }
        EmitEvent(cid, new
        {
            event_kind = "command_lifecycle",
            phase = "failed",
            global_name = e.GlobalCommandName ?? string.Empty,
        });
    }

    private void OnObjectOpenedForModify(object sender, ObjectEventArgs e)
    {
        if (_paused || e.DBObject is not Entity entity) return;
        CanonicalEntityRecordDto? before = CanonicalSerializer.TrySerializeEntity(entity);
        if (before is not null && !_beforeSnapshots.ContainsKey(before.Handle))
        {
            _beforeSnapshots[before.Handle] = before;
        }
    }

    private void OnObjectAppended(object sender, ObjectEventArgs e)
    {
        if (_paused || e.DBObject is not Entity entity) return;
        CanonicalEntityRecordDto? after = CanonicalSerializer.TrySerializeEntity(entity);
        if (after is null) return;
        EmitEvent(CurrentCommandId(), new
        {
            event_kind = "entity_delta",
            delta = new
            {
                delta_kind = "appended",
                handle = after.Handle,
                after,
            },
        });
    }

    private void OnObjectModified(object sender, ObjectEventArgs e)
    {
        if (_paused || e.DBObject is not Entity entity) return;
        CanonicalEntityRecordDto? after = CanonicalSerializer.TrySerializeEntity(entity);
        if (after is null) return;
        if (!_beforeSnapshots.Remove(after.Handle, out CanonicalEntityRecordDto? before))
        {
            return;
        }
        // Skip AutoCAD internal no-op ObjectModified notifications where canonical state is unchanged.
        if (string.Equals(
                AtomicProtocol.CanonicalJson(before),
                AtomicProtocol.CanonicalJson(after),
                StringComparison.Ordinal))
        {
            return;
        }
        EmitEvent(CurrentCommandId(), new
        {
            event_kind = "entity_delta",
            delta = new
            {
                delta_kind = "modified",
                handle = after.Handle,
                before,
                after,
            },
        });
    }

    private void OnObjectErased(object sender, ObjectErasedEventArgs e)
    {
        if (_paused || e.DBObject is not Entity entity) return;
        CanonicalEntityRecordDto? rec = CanonicalSerializer.TrySerializeEntity(entity);
        if (rec is null) return;
        if (e.Erased)
        {
            EmitEvent(CurrentCommandId(), new
            {
                event_kind = "entity_delta",
                delta = new
                {
                    delta_kind = "erased",
                    handle = rec.Handle,
                    before = rec,
                },
            });
        }
        else
        {
            EmitEvent(CurrentCommandId(), new
            {
                event_kind = "entity_delta",
                delta = new
                {
                    delta_kind = "un_erased",
                    handle = rec.Handle,
                    after = rec,
                },
            });
        }
    }

    private void OnObjectReappended(object sender, ObjectEventArgs e)
    {
        if (_paused || e.DBObject is not Entity entity) return;
        CanonicalEntityRecordDto? after = CanonicalSerializer.TrySerializeEntity(entity);
        if (after is null) return;
        EmitEvent(CurrentCommandId(), new
        {
            event_kind = "entity_delta",
            delta = new
            {
                delta_kind = "un_erased",
                handle = after.Handle,
                after,
            },
        });
    }

    private void OnPromptedForPoint(object sender, PromptPointResultEventArgs e)
    {
        if (_paused || e.Result.Status != PromptStatus.OK) return;
        var ptUcs = e.Result.Value;
        var ptWcs = ptUcs.TransformBy(_doc.Editor.CurrentUserCoordinateSystem);
        uint osmode = (uint)(TryReadIntSysVar("OSMODE") ?? 0);
        EmitEvent(CurrentCommandId(), new
        {
            event_kind = "prompt_interaction",
            prompt = "point",
            kind = new
            {
                input_kind = "pick_point",
                wcs = new[] { ptWcs.X, ptWcs.Y, ptWcs.Z },
                ucs = new[] { ptUcs.X, ptUcs.Y, ptUcs.Z },
                osmode_active = osmode,
            },
        });
    }

    private void OnPromptedForEntity(object sender, PromptEntityResultEventArgs e)
    {
        if (_paused || e.Result.Status != PromptStatus.OK) return;
        var ptWcs = e.Result.PickedPoint.TransformBy(_doc.Editor.CurrentUserCoordinateSystem);
        EmitEvent(CurrentCommandId(), new
        {
            event_kind = "prompt_interaction",
            prompt = "entity",
            kind = new
            {
                input_kind = "entity_pick",
                handle = e.Result.ObjectId.Handle.ToString().ToUpperInvariant(),
                pick_wcs = new[] { ptWcs.X, ptWcs.Y, ptWcs.Z },
            },
        });
    }

    private void OnPromptedForSelection(object sender, PromptSelectionResultEventArgs e)
    {
        if (_paused || e.Result.Status != PromptStatus.OK || e.Result.Value is null) return;
        var handles = new List<string>();
        foreach (ObjectId id in e.Result.Value.GetObjectIds())
        {
            handles.Add(id.Handle.ToString().ToUpperInvariant());
        }
        EmitEvent(CurrentCommandId(), new
        {
            event_kind = "prompt_interaction",
            prompt = "selection",
            kind = new
            {
                input_kind = "selection_set",
                handles,
                method = "other",
            },
        });
    }

    private void OnSystemVariableChanged(object sender, Autodesk.AutoCAD.ApplicationServices.SystemVariableChangedEventArgs e)
    {
        if (_paused || !ReferenceEquals(CoreApp.DocumentManager.MdiActiveDocument, _doc) || !TrackedSysVars.Contains(e.Name)) return;
        object? raw = CoreApp.GetSystemVariable(e.Name);
        object? typed = ToSysVarValue(raw);
        if (typed is null) return;
        EmitEvent(CurrentCommandId(), new
        {
            event_kind = "sys_var_delta",
            name = e.Name.ToUpperInvariant(),
            after = typed,
        });
    }

    private void EmitKeyframe()
    {
        SortedDictionary<string, CanonicalEntityRecordDto> entities =
            CanonicalSerializer.SnapshotModelSpace(_doc.Database);
        SortedDictionary<string, object> sysvars = CaptureTrackedSysVars();
        string sha = AtomicProtocol.ComputeStateSha256(entities, sysvars);
        EmitEvent(null, new
        {
            event_kind = "scene_keyframe",
            command_count = _completedCommands,
            entity_count = entities.Count,
            state_sha256 = sha,
            entities,
            sysvars,
        }, flushToDisk: true);
    }

    private void EmitEvent(ulong? commandId, object payload, bool flushToDisk = false)
    {
        var env = new TraceEventEnvelopeDto
        {
            SessionId = _manifest.SessionId,
            Seq = _nextSeq++,
            CommandId = commandId,
            NestDepth = (uint)_commandStack.Count,
            Ucs = CanonicalSerializer.CaptureActiveUcs(),
            Payload = payload,
        };
        AtomicProtocol.AppendJsonLine(_eventsPath, env, flushToDisk);
    }

    private void WriteManifest()
    {
        byte[] bytes = System.Text.Json.JsonSerializer.SerializeToUtf8Bytes(
            _manifest,
            AtomicProtocol.PrettyJsonOptions);
        AtomicProtocol.WriteSyncedBytes(Path.Combine(_sessionDir, "session.manifest.json"), bytes);
    }

    private ulong? CurrentCommandId() => _commandStack.Count > 0 ? _commandStack.Peek() : null;

    private static SortedDictionary<string, object> CaptureTrackedSysVars()
    {
        var dict = new SortedDictionary<string, object>(StringComparer.Ordinal);
        foreach (string name in TrackedSysVars)
        {
            object? val = ToSysVarValue(CoreApp.GetSystemVariable(name));
            if (val is not null)
            {
                dict[name.ToUpperInvariant()] = val;
            }
        }
        return dict;
    }

    private static object? ToSysVarValue(object? raw) => raw switch
    {
        null => null,
        short s => new { var_type = "int", value = (long)s },
        int i => new { var_type = "int", value = (long)i },
        long l => new { var_type = "int", value = l },
        double d when double.IsFinite(d) => new { var_type = "float", value = d },
        string str => new { var_type = "text", value = str },
        Autodesk.AutoCAD.Geometry.Point2d p2 => new { var_type = "point2", value = new[] { p2.X, p2.Y } },
        Autodesk.AutoCAD.Geometry.Point3d p3 => new { var_type = "point3", value = new[] { p3.X, p3.Y, p3.Z } },
        _ => null,
    };

    private static int? TryReadIntSysVar(string name)
    {
        object? raw = CoreApp.GetSystemVariable(name);
        return raw is null ? null : Convert.ToInt32(raw);
    }
}
