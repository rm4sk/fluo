using System.Threading.Channels;
using CommunityToolkit.Mvvm.ComponentModel;
using Fluo.Core;
using Fluo.Core.Library;
using Fluo.Core.Models;
using Fluo.Core.Settings;
using Fluo.Core.Vndb;

namespace Fluo.App.Services;

/// <summary>
/// Фоновая очередь VNDB: автоопределение новых игр и обновление устаревших метаданных.
/// Запросы выполняются последовательно (ограничения API), интерфейс не блокируется.
/// При отсутствии сети очередь сохраняется и повторяется позже.
/// </summary>
public sealed partial class MetadataQueue : ObservableObject, IDisposable
{
    private enum JobKind { Identify, Refresh }
    private readonly record struct Job(long GameId, JobKind Kind);

    private readonly MetadataService _meta;
    private readonly LibraryService _library;
    private readonly SettingsService _settings;
    private readonly Channel<Job> _channel = Channel.CreateUnbounded<Job>();
    private readonly CancellationTokenSource _cts = new();
    private readonly HashSet<long> _queued = new();
    private readonly List<Job> _deferred = new();
    private int _total, _done;

    [ObservableProperty] private string? _statusText;
    [ObservableProperty] private bool _isBusy;
    [ObservableProperty] private bool _isOffline;

    public event Action<Game>? GameProcessed;

    public MetadataQueue(MetadataService meta, LibraryService library, SettingsService settings)
    {
        _meta = meta; _library = library; _settings = settings;
        _ = Task.Run(WorkerAsync);
    }

    public void EnqueueIdentify(Game g) => Enqueue(new Job(g.Id, JobKind.Identify));
    public void EnqueueRefresh(Game g) => Enqueue(new Job(g.Id, JobKind.Refresh));

    private void Enqueue(Job j)
    {
        lock (_queued)
        {
            if (!_queued.Add(j.GameId)) return;
            _total++;
        }
        _channel.Writer.TryWrite(j);
        UpdateStatus();
    }

    /// <summary>Постановка в очередь всех неопределённых и устаревших игр (при запуске).</summary>
    public void EnqueueMaintenance()
    {
        foreach (var g in _library.Games)
        {
            if (g.IsMissing) continue;
            if (g.VndbId == null && g.IdentifyState == IdentifyState.None && _settings.Current.VndbAutoIdentify) EnqueueIdentify(g);
            else if (g.VndbId != null && (_meta.IsStale(g) || g.Meta == null)) EnqueueRefresh(g);
        }
    }

    public void RetryDeferred()
    {
        List<Job> list;
        lock (_deferred) { list = _deferred.ToList(); _deferred.Clear(); }
        IsOffline = false;
        foreach (var j in list) Enqueue(j);
    }

    private void UpdateStatus()
    {
        int remaining;
        lock (_queued) remaining = _queued.Count;
        System.Windows.Application.Current?.Dispatcher.BeginInvoke(() =>
        {
            IsBusy = remaining > 0;
            StatusText = remaining > 0 ? $"VNDB: обработка {Math.Min(_done + 1, _total)} из {_total}…" : IsOffline ? "VNDB недоступен — работа офлайн" : null;
            if (remaining == 0) { _total = 0; _done = 0; }
        });
    }

    private async Task WorkerAsync()
    {
        var ct = _cts.Token;
        try
        {
            await foreach (var job in _channel.Reader.ReadAllAsync(ct))
            {
                var g = _library.Find(job.GameId);
                try
                {
                    if (g != null)
                    {
                        if (job.Kind == JobKind.Identify)
                        {
                            var (res, cands) = await _meta.AutoIdentifyAsync(g, ct);
                            if (res == MetadataService.AutoResult.Offline) throw new VndbException("offline", true);
                            if (res == MetadataService.AutoResult.Linked)
                                Log.Info($"VNDB: «{g.Title}» → {g.VndbId}");
                        }
                        else
                        {
                            await _meta.RefreshAsync(g, false, ct);
                        }
                        _library.NotifyUpdated(g);
                        GameProcessed?.Invoke(g);
                    }
                }
                catch (VndbException ex) when (ex.IsNetworkError)
                {
                    lock (_deferred) _deferred.Add(job);
                    if (!IsOffline)
                    {
                        System.Windows.Application.Current?.Dispatcher.BeginInvoke(() => IsOffline = true);
                        Log.Warn("VNDB недоступен: " + ex.Message);
                    }
                }
                catch (OperationCanceledException) { break; }
                catch (Exception ex)
                {
                    Log.Error($"VNDB задача для {g?.Title}", ex);
                }
                finally
                {
                    lock (_queued) { _queued.Remove(job.GameId); _done++; }
                    UpdateStatus();
                }
            }
        }
        catch (OperationCanceledException) { }
    }

    public void Dispose() => _cts.Cancel();
}
