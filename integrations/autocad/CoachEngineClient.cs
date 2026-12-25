using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace CADLearn.AutoCad;

/// <summary>
/// Thin, read-only stdio NDJSON IPC client talking to local <c>cadl coach-stdio</c>.
/// All verification rules live in the Rust engine; this client never mutates AutoCAD drawings.
/// </summary>
public sealed class CoachEngineClient : IDisposable
{
    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    private readonly Process _process;
    private readonly StreamWriter _stdin;
    private readonly StreamReader _stdout;
    private readonly object _sync = new();
    private bool _disposed;

    public CoachEngineClient(string cadlExecutablePath, string planJsonPath)
    {
        var psi = new ProcessStartInfo
        {
            FileName = cadlExecutablePath,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        psi.ArgumentList.Add("coach-stdio");
        psi.ArgumentList.Add("--plan");
        psi.ArgumentList.Add(planJsonPath);

        _process = Process.Start(psi)
            ?? throw new InvalidOperationException("Failed to launch local cadl coach-stdio process.");
        _stdin = _process.StandardInput;
        _stdout = _process.StandardOutput;
    }

    public CoachFeedback SendEvent(LiveCadEvent cadEvent)
    {
        lock (_sync)
        {
            ObjectDisposedException.ThrowIf(_disposed, this);
            var payload = JsonSerializer.Serialize(cadEvent, JsonOpts);
            _stdin.WriteLine(payload);
            _stdin.Flush();

            var response = _stdout.ReadLine()
                ?? throw new IOException("cadl coach-stdio exited unexpectedly before returning feedback.");
            return JsonSerializer.Deserialize<CoachFeedback>(response, JsonOpts)
                ?? throw new InvalidDataException("Malformed CoachFeedback JSON from cadl coach-stdio.");
        }
    }

    public void Dispose()
    {
        lock (_sync)
        {
            if (_disposed)
            {
                return;
            }
            _disposed = true;
            try { _stdin.Dispose(); } catch { /* ignore shutdown race */ }
            try
            {
                if (!_process.HasExited)
                {
                    _process.WaitForExit(1500);
                }
                if (!_process.HasExited)
                {
                    _process.Kill(entireProcessTree: true);
                }
            }
            catch { /* ignore shutdown race */ }
            finally
            {
                _stdout.Dispose();
                _process.Dispose();
            }
        }
    }
}
