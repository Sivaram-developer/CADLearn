using System.Diagnostics;
using System.IO;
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

    private static readonly TimeSpan ReadTimeout = TimeSpan.FromSeconds(5);

    private readonly Process _process;
    private readonly StreamWriter _stdin;
    private readonly StreamReader _stdout;
    private readonly Task<string> _stderrTask;
    private readonly object _sync = new();
    private int _disposed;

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
        _stderrTask = _process.StandardError.ReadToEndAsync();
    }

    private string ReadStderrBrief()
    {
        try
        {
            if (_stderrTask.Wait(TimeSpan.FromMilliseconds(250)))
            {
                string text = _stderrTask.GetAwaiter().GetResult().Trim();
                return string.IsNullOrEmpty(text) ? string.Empty : $" stderr: {text}";
            }
        }
        catch { /* ignore shutdown race */ }
        return string.Empty;
    }

    public CoachFeedback SendEvent(LiveCadEvent cadEvent)
    {
        lock (_sync)
        {
            ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
            var payload = JsonSerializer.Serialize(cadEvent, JsonOpts);
            _stdin.WriteLine(payload);
            _stdin.Flush();

            var readTask = _stdout.ReadLineAsync();
            if (!readTask.Wait(ReadTimeout))
            {
                try { _process.Kill(entireProcessTree: true); } catch { /* ignore shutdown race */ }
                throw new TimeoutException(
                    $"Timed out waiting for cadl coach-stdio feedback after {ReadTimeout.TotalSeconds:0}s.{ReadStderrBrief()}");
            }
            var response = readTask.GetAwaiter().GetResult()
                ?? throw new IOException($"cadl coach-stdio exited unexpectedly before returning feedback.{ReadStderrBrief()}");
            return JsonSerializer.Deserialize<CoachFeedback>(response, JsonOpts)
                ?? throw new InvalidDataException("Malformed CoachFeedback JSON from cadl coach-stdio.");
        }
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) != 0)
        {
            return;
        }
        // Kill the child process before taking _sync so any blocked ReadLineAsync unblocks immediately.
        try
        {
            if (!_process.HasExited)
            {
                _process.Kill(entireProcessTree: true);
            }
        }
        catch { /* ignore shutdown race */ }
        lock (_sync)
        {
            _ = _stderrTask.ContinueWith(static t => _ = t.Exception, TaskContinuationOptions.OnlyOnFaulted);
            try { _stdin.Dispose(); } catch { /* ignore shutdown race */ }
            try { _stdout.Dispose(); } catch { /* ignore shutdown race */ }
            try { _process.Dispose(); } catch { /* ignore shutdown race */ }
        }
    }
}
