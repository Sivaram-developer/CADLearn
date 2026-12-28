#if AUTOCAD_SDK
using System.Drawing;
using System.IO;
using System.Text.Json;
using System.Windows.Forms;
using Autodesk.AutoCAD.Runtime;
using Autodesk.AutoCAD.Windows;

[assembly: ExtensionApplication(typeof(CADLearn.AutoCad.CoachPalettePlugin))]
[assembly: CommandClass(typeof(CADLearn.AutoCad.CoachPalettePlugin))]

namespace CADLearn.AutoCad;

/// <summary>
/// Thin AutoCAD PaletteSet entry point exposing the <c>CADLCOACH</c> command (read-only by default).
/// </summary>
public sealed class CoachPalettePlugin : IExtensionApplication
{
    private static PaletteSet? _palette;
    private static CoachPaletteControl? _control;

    public void Initialize()
    {
        // Lazy PaletteSet creation when user runs CADLCOACH.
    }

    public void Terminate()
    {
        _control?.Dispose();
        _control = null;
        _palette?.Dispose();
        _palette = null;
    }

    [CommandMethod("CADLCOACH")]
    public void ShowCoachPalette()
    {
        if (_palette is null)
        {
            _palette = new PaletteSet("CADLearn Coach (Read-Only)")
            {
                MinimumSize = new Size(280, 320),
                Style = PaletteSetStyles.ShowCloseButton | PaletteSetStyles.ShowAutoHideButton,
            };
            _control = new CoachPaletteControl();
            _palette.Add("Guided Coach", _control);
        }
        _palette.Visible = true;
    }
}

internal sealed class CoachPaletteControl : UserControl
{
    private readonly Label _titleLabel = new() { AutoSize = true, Font = new Font("Segoe UI", 10f, FontStyle.Bold) };
    private readonly Label _progressLabel = new() { AutoSize = true, Text = "No coaching plan loaded." };
    private readonly Label _statusLabel = new() { AutoSize = true, Text = "State: idle (read-only)" };
    private readonly TextBox _messageBox = new() { Multiline = true, ReadOnly = true, Dock = DockStyle.Fill, ScrollBars = ScrollBars.Vertical };
    private CoachEngineClient? _client;
    private AutoCadEventBridge? _bridge;

    public CoachPaletteControl()
    {
        var btnLoad = new Button { Text = "Load Plan JSON...", AutoSize = true };
        btnLoad.Click += (_, _) => LoadPlanInteractive();

        var header = new FlowLayoutPanel
        {
            Dock = DockStyle.Top,
            FlowDirection = FlowDirection.TopDown,
            AutoSize = true,
            Padding = new Padding(8),
        };
        _titleLabel.Text = "CADLearn Guided Coach";
        header.Controls.AddRange([_titleLabel, btnLoad, _progressLabel, _statusLabel]);

        Controls.Add(_messageBox);
        Controls.Add(header);
    }

    private void LoadPlanInteractive()
    {
        using var dialog = new System.Windows.Forms.OpenFileDialog
        {
            Title = "Select CADLearn Coach Plan JSON",
            Filter = "Coach Plan JSON (*.json)|*.json",
        };
        if (dialog.ShowDialog() != DialogResult.OK)
        {
            return;
        }
        try
        {
            var json = File.ReadAllText(dialog.FileName);
            var plan = JsonSerializer.Deserialize<CoachPlan>(json)
                ?? throw new InvalidDataException("Invalid coach plan JSON.");
            if (plan.Schema != "cadl.coach.plan")
            {
                throw new InvalidDataException($"Unsupported schema '{plan.Schema}'.");
            }
            var cadlExe = Environment.GetEnvironmentVariable("CADL_CLI_PATH") ?? "cadl.exe";
            TearDownSession();
            _client = new CoachEngineClient(cadlExe, dialog.FileName);
            _bridge = new AutoCadEventBridge(_client, UpdateFeedback, ShowError);
            _progressLabel.Text = $"Step 0 / {plan.Steps.Count} — Next: {(plan.Steps.Count > 0 ? plan.Steps[0].Command : "Complete")}";
            _statusLabel.Text = "State: waiting (read-only)";
            _messageBox.Text = $"Loaded '{plan.Title}' ({plan.Steps.Count} steps). Run commands normally in AutoCAD.";
        }
        catch (System.Exception ex)
        {
            ShowError(ex.Message);
        }
    }

    private void UpdateFeedback(CoachFeedback fb)
    {
        if (InvokeRequired)
        {
            BeginInvoke(() => UpdateFeedback(fb));
            return;
        }
        _progressLabel.Text = $"Step {fb.CurrentStepIndex} / {fb.TotalSteps} — Next: {fb.ExpectedCommand ?? "Complete"}";
        _statusLabel.Text = $"State: {fb.State} (read-only)";
        _messageBox.Text = fb.Message;
    }

    private void ShowError(string message)
    {
        if (InvokeRequired)
        {
            BeginInvoke(() => ShowError(message));
            return;
        }
        _statusLabel.Text = "State: error";
        _messageBox.Text = message;
    }

    private void TearDownSession()
    {
        _bridge?.Dispose();
        _bridge = null;
        _client?.Dispose();
        _client = null;
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            TearDownSession();
        }
        base.Dispose(disposing);
    }
}
#endif
