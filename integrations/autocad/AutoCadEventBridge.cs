#if AUTOCAD_SDK
using Autodesk.AutoCAD.ApplicationServices;
using Autodesk.AutoCAD.DatabaseServices;
using AcadApp = Autodesk.AutoCAD.ApplicationServices.Application;

namespace CADLearn.AutoCad;

/// <summary>
/// Read-only event hook adapter forwarding AutoCAD command and object events to <see cref="CoachEngineClient"/>.
/// Never starts write transactions or modifies database entities.
/// </summary>
public sealed class AutoCadEventBridge : IDisposable
{
    private readonly CoachEngineClient _client;
    private readonly Action<CoachFeedback> _onFeedback;
    private readonly Action<string> _onError;
    private Document? _document;
    private Database? _database;
    private bool _disposed;

    public AutoCadEventBridge(
        CoachEngineClient client,
        Action<CoachFeedback> onFeedback,
        Action<string> onError)
    {
        _client = client;
        _onFeedback = onFeedback;
        _onError = onError;
        Attach(AcadApp.DocumentManager.MdiActiveDocument);
        AcadApp.DocumentManager.DocumentActivated += OnDocumentActivated;
    }

    private void OnDocumentActivated(object? sender, DocumentCollectionEventArgs e)
    {
        Attach(e.Document);
    }

    private void Attach(Document? doc)
    {
        DetachCurrent();
        if (doc is null)
        {
            return;
        }
        _document = doc;
        _database = doc.Database;
        _document.CommandWillStart += OnCommandWillStart;
        _document.CommandEnded += OnCommandEnded;
        _document.CommandCancelled += OnCommandCancelled;
        _database.ObjectAppended += OnObjectAppended;
        _database.ObjectModified += OnObjectModified;
    }

    private void DetachCurrent()
    {
        if (_document is not null)
        {
            _document.CommandWillStart -= OnCommandWillStart;
            _document.CommandEnded -= OnCommandEnded;
            _document.CommandCancelled -= OnCommandCancelled;
            _document = null;
        }
        if (_database is not null)
        {
            _database.ObjectAppended -= OnObjectAppended;
            _database.ObjectModified -= OnObjectModified;
            _database = null;
        }
    }

    private void Forward(LiveCadEvent ev)
    {
        if (_disposed)
        {
            return;
        }
        try
        {
            _onFeedback(_client.SendEvent(ev));
        }
        catch (Exception ex)
        {
            _onError(ex.Message);
        }
    }

    private void OnCommandWillStart(object sender, CommandEventArgs e) =>
        Forward(new LiveCadEvent("command_will_start", Command: e.GlobalCommandName, TimestampMs: DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()));

    private void OnCommandEnded(object sender, CommandEventArgs e) =>
        Forward(new LiveCadEvent("command_ended", Command: e.GlobalCommandName, TimestampMs: DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()));

    private void OnCommandCancelled(object sender, CommandEventArgs e) =>
        Forward(new LiveCadEvent("command_cancelled", Command: e.GlobalCommandName, TimestampMs: DateTimeOffset.UtcNow.ToUnixTimeMilliseconds()));

    private void OnObjectAppended(object sender, ObjectEventArgs e) =>
        Forward(new LiveCadEvent(
            "object_appended",
            EntityType: e.DBObject.GetRXClass().DxfName,
            Handle: e.DBObject.Handle.ToString(),
            Layer: e.DBObject is Entity ent ? ent.Layer : null));

    private void OnObjectModified(object sender, ObjectEventArgs e) =>
        Forward(new LiveCadEvent(
            "object_modified",
            EntityType: e.DBObject.GetRXClass().DxfName,
            Handle: e.DBObject.Handle.ToString(),
            Layer: e.DBObject is Entity ent ? ent.Layer : null));

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        AcadApp.DocumentManager.DocumentActivated -= OnDocumentActivated;
        DetachCurrent();
    }
}
#endif
