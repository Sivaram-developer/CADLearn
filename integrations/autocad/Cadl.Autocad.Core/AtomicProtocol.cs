// Licensed under the Apache License, Version 2.0.
// Atomic NTFS job-state transitions and durable append-only JSONL I/O matching crates/cadl-bridge and crates/cadl-trace.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Cadl.Autocad.Core;

public static class AtomicProtocol
{
    public const string JobReadyFile = "job.ready.json";
    public const string JobClaimedFile = "job.claimed.json";
    public const string JobCancelledFile = "job.cancelled.json";
    public const string TransitionLockFile = "job.transition.lock";
    public const string ReceiptTmpFile = "receipt.tmp.json";
    public const string ReceiptDoneFile = "receipt.done.json";
    public const string ReceiptFailedFile = "receipt.failed.json";

    public static readonly JsonSerializerOptions JsonOptions = new()
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        WriteIndented = false,
    };

    public static readonly JsonSerializerOptions PrettyJsonOptions = new()
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        WriteIndented = true,
    };

    public static string Sha256Hex(byte[] data)
    {
        byte[] hash = SHA256.HashData(data);
        return Convert.ToHexString(hash).ToLowerInvariant();
    }

    public static string Sha256FileHex(string path)
    {
        // accoreconsole.exe /i holds the active working copy open; allow shared read/write/delete.
        using var stream = new FileStream(
            path,
            FileMode.Open,
            FileAccess.Read,
            FileShare.ReadWrite | FileShare.Delete);
        byte[] hash = SHA256.HashData(stream);
        return Convert.ToHexString(hash).ToLowerInvariant();
    }

    /// <summary>
    /// Computes canonical key-sorted JSON matching Rust <c>cadl_trace::compute_state_sha256</c>:
    /// ordinal-sorted object keys, normalized integer-valued finite floats (<c>0.0</c> -&gt; <c>0</c>,
    /// <c>-0.0</c> -&gt; <c>0</c>), and minimal string escaping.
    /// </summary>
    public static string CanonicalJson(object value)
    {
        byte[] raw = JsonSerializer.SerializeToUtf8Bytes(value, JsonOptions);
        using var doc = JsonDocument.Parse(raw);
        var sb = new StringBuilder(raw.Length);
        WriteCanonicalElement(doc.RootElement, sb);
        return sb.ToString();
    }

    public static string ComputeStateSha256(
        SortedDictionary<string, CanonicalEntityRecordDto> entities,
        SortedDictionary<string, object> sysvars)
    {
        var envelope = new Dictionary<string, object>(2)
        {
            ["entities"] = entities,
            ["sysvars"] = sysvars,
        };
        byte[] canonical = Encoding.UTF8.GetBytes(CanonicalJson(envelope));
        return Sha256Hex(canonical);
    }

    private static void WriteCanonicalElement(JsonElement el, StringBuilder sb)
    {
        switch (el.ValueKind)
        {
            case JsonValueKind.Null:
                sb.Append("null");
                break;
            case JsonValueKind.True:
                sb.Append("true");
                break;
            case JsonValueKind.False:
                sb.Append("false");
                break;
            case JsonValueKind.Number:
                WriteCanonicalNumber(el, sb);
                break;
            case JsonValueKind.String:
                WriteCanonicalString(el.GetString() ?? string.Empty, sb);
                break;
            case JsonValueKind.Array:
                sb.Append('[');
                bool firstItem = true;
                foreach (JsonElement item in el.EnumerateArray())
                {
                    if (!firstItem) sb.Append(',');
                    firstItem = false;
                    WriteCanonicalElement(item, sb);
                }
                sb.Append(']');
                break;
            case JsonValueKind.Object:
                var props = new List<JsonProperty>();
                foreach (JsonProperty p in el.EnumerateObject())
                {
                    props.Add(p);
                }
                props.Sort((a, b) => string.CompareOrdinal(a.Name, b.Name));
                sb.Append('{');
                for (int i = 0; i < props.Count; i++)
                {
                    if (i > 0) sb.Append(',');
                    WriteCanonicalString(props[i].Name, sb);
                    sb.Append(':');
                    WriteCanonicalElement(props[i].Value, sb);
                }
                sb.Append('}');
                break;
            default:
                throw new InvalidDataException($"Unsupported JSON token kind: {el.ValueKind}");
        }
    }

    private static void WriteCanonicalNumber(JsonElement el, StringBuilder sb)
    {
        if (el.TryGetInt64(out long i64))
        {
            sb.Append(i64.ToString(CultureInfo.InvariantCulture));
            return;
        }
        if (el.TryGetUInt64(out ulong u64))
        {
            sb.Append(u64.ToString(CultureInfo.InvariantCulture));
            return;
        }
        double d = el.GetDouble();
        if (!double.IsFinite(d))
        {
            throw new InvalidDataException($"Non-finite number in canonical JSON: {el.GetRawText()}");
        }
        if (d == 0.0)
        {
            sb.Append('0');
            return;
        }
        if (Math.Truncate(d) == d && Math.Abs(d) < 9_007_199_254_740_992.0)
        {
            sb.Append(((long)d).ToString(CultureInfo.InvariantCulture));
            return;
        }
        sb.Append(d.ToString("R", CultureInfo.InvariantCulture));
    }

    private static void WriteCanonicalString(string s, StringBuilder sb)
    {
        sb.Append('"');
        foreach (char c in s)
        {
            switch (c)
            {
                case '"': sb.Append("\\\""); break;
                case '\\': sb.Append("\\\\"); break;
                case '\b': sb.Append("\\b"); break;
                case '\f': sb.Append("\\f"); break;
                case '\n': sb.Append("\\n"); break;
                case '\r': sb.Append("\\r"); break;
                case '\t': sb.Append("\\t"); break;
                default:
                    if (c < 0x20)
                    {
                        sb.Append("\\u");
                        sb.Append(((int)c).ToString("x4", CultureInfo.InvariantCulture));
                    }
                    else
                    {
                        sb.Append(c);
                    }
                    break;
            }
        }
        sb.Append('"');
    }

    public static void WriteSyncedBytes(string path, byte[] bytes)
    {
        using var fs = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.None);
        fs.Write(bytes, 0, bytes.Length);
        fs.Flush(flushToDisk: true);
    }

    public static void AppendJsonLineSynced(string path, object record)
    {
        string line = JsonSerializer.Serialize(record, JsonOptions) + "\n";
        byte[] bytes = Encoding.UTF8.GetBytes(line);
        using var fs = new FileStream(path, FileMode.Append, FileAccess.Write, FileShare.Read);
        fs.Write(bytes, 0, bytes.Length);
        fs.Flush(flushToDisk: true);
    }

    public static HeadlessJobDto ClaimJob(string jobDir)
    {
        string lockPath = Path.Combine(jobDir, TransitionLockFile);
        FileStream? lockStream = new(lockPath, FileMode.CreateNew, FileAccess.Write, FileShare.None);
        try
        {
            string claimed = Path.Combine(jobDir, JobClaimedFile);
            string cancelled = Path.Combine(jobDir, JobCancelledFile);
            string ready = Path.Combine(jobDir, JobReadyFile);
            if (File.Exists(claimed))
            {
                throw new InvalidOperationException("Job was already claimed.");
            }
            if (File.Exists(cancelled))
            {
                throw new InvalidOperationException("Job was cancelled prior to claiming.");
            }
            if (!File.Exists(ready))
            {
                throw new FileNotFoundException("job.ready.json not found.", ready);
            }

            File.Move(ready, claimed, overwrite: false);
            string json = File.ReadAllText(claimed, Encoding.UTF8);
            return JsonSerializer.Deserialize<HeadlessJobDto>(json, JsonOptions)
                ?? throw new InvalidDataException("Failed to deserialize job.claimed.json.");
        }
        finally
        {
            lockStream?.Dispose();
            lockStream = null;
            try { File.Delete(lockPath); } catch (IOException) { }
        }
    }

    public static void WriteReceipt(string jobDir, JobReceiptDto receipt)
    {
        string lockPath = Path.Combine(jobDir, TransitionLockFile);
        FileStream? lockStream = new(lockPath, FileMode.CreateNew, FileAccess.Write, FileShare.None);
        try
        {
            if (!File.Exists(Path.Combine(jobDir, JobClaimedFile)))
            {
                throw new InvalidOperationException("Refusing to write receipt without job.claimed.json.");
            }
            string targetName = receipt.Status == "done" ? ReceiptDoneFile : ReceiptFailedFile;
            string tmp = Path.Combine(jobDir, ReceiptTmpFile);
            string target = Path.Combine(jobDir, targetName);
            byte[] json = JsonSerializer.SerializeToUtf8Bytes(receipt, PrettyJsonOptions);
            WriteSyncedBytes(tmp, json);
            File.Move(tmp, target, overwrite: false);
        }
        finally
        {
            lockStream?.Dispose();
            lockStream = null;
            try { File.Delete(lockPath); } catch (IOException) { }
        }
    }
}
