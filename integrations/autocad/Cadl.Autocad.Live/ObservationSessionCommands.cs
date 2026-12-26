// Licensed under the Apache License, Version 2.0.
// Explicit user-invoked commands controlling live AutoCAD observation sessions.

using System;
using System.IO;
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.EditorInput;
using Autodesk.AutoCAD.Runtime;
using CoreApp = Autodesk.AutoCAD.ApplicationServices.Core.Application;

namespace Cadl.Autocad.Live;

public sealed class ObservationSessionCommands
{
    private static LiveReactorManager? _activeSession;

    [CommandMethod("CADL_RECORD_START")]
    public void RecordStart()
    {
        Document? doc = CoreApp.DocumentManager.MdiActiveDocument;
        if (doc is null) return;
        Editor ed = doc.Editor;

        if (_activeSession is not null)
        {
            ed.WriteMessage("\n[CADL] A recording session is already active. Run CADL_RECORD_STOP first.");
            return;
        }

        PromptResult res = ed.GetString(new PromptStringOptions("\n[CADL] Session output directory: ")
        {
            AllowSpaces = true,
        });
        if (res.Status != PromptStatus.OK || string.IsNullOrWhiteSpace(res.StringResult))
        {
            return;
        }

        string dir = res.StringResult.Trim();
        LiveReactorManager? session = null;
        session = new LiveReactorManager(doc, dir, onDocumentClosed: () =>
        {
            if (ReferenceEquals(_activeSession, session))
            {
                _activeSession = null;
            }
        });
        _activeSession = session;
        ed.WriteMessage($"\n[CADL] Recording started ({session.Manifest.HostClr}) -> {Path.Combine(dir, "events.jsonl")}");
    }

    [CommandMethod("CADL_RECORD_MARK_STAGE")]
    public void RecordMarkStage()
    {
        Document? doc = CoreApp.DocumentManager.MdiActiveDocument;
        if (doc is null || _activeSession is null) return;

        PromptResult res = doc.Editor.GetString(new PromptStringOptions("\n[CADL] Stage label: ")
        {
            AllowSpaces = true,
        });
        if (res.Status == PromptStatus.OK && !string.IsNullOrWhiteSpace(res.StringResult))
        {
            _activeSession.MarkStage(res.StringResult.Trim());
        }
    }

    [CommandMethod("CADL_RECORD_PAUSE")]
    public void RecordPause()
    {
        _activeSession?.SetPaused(true);
        CoreApp.DocumentManager.MdiActiveDocument?.Editor.WriteMessage("\n[CADL] Recording paused.");
    }

    [CommandMethod("CADL_RECORD_RESUME")]
    public void RecordResume()
    {
        _activeSession?.SetPaused(false);
        CoreApp.DocumentManager.MdiActiveDocument?.Editor.WriteMessage("\n[CADL] Recording resumed.");
    }

    [CommandMethod("CADL_RECORD_STOP")]
    public void RecordStop()
    {
        Document? doc = CoreApp.DocumentManager.MdiActiveDocument;
        if (_activeSession is null)
        {
            doc?.Editor.WriteMessage("\n[CADL] No active recording session.");
            return;
        }

        LiveReactorManager session = _activeSession;
        string dir = session.SessionDir;
        try
        {
            session.Stop(exportPairedDxf: true);
        }
        finally
        {
            try
            {
                session.Dispose();
            }
            finally
            {
                _activeSession = null;
            }
        }
        doc?.Editor.WriteMessage($"\n[CADL] Recording stopped cleanly -> {dir}");
    }
}
