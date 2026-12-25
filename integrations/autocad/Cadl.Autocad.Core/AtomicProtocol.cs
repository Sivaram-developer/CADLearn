// Licensed under the Apache License, Version 2.0.
// Atomic NTFS job-state transitions and durable append-only JSONL I/O matching crates/cadl-bridge and crates/cadl-trace.

using System;
using System.Collections.Generic;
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

    public static string ComputeStateSha256(
        SortedDictionary<string, CanonicalEntityRecordDto> entities,
        SortedDictionary<string, object> sysvars)
    {
        var envelope = new Dictionary<string, object>(2)
        {
            ["entities"] = entities,
            ["sysvars"] = sysvars,
        };
        byte[] json = JsonSerializer.SerializeToUtf8Bytes(envelope, JsonOptions);
        return Sha256Hex(json);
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
