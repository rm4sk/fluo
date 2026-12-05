using System.Collections.ObjectModel;
using System.Windows;
using System.Windows.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;

namespace Fluo.App.Services;

public enum ToastKind { Info, Success, Warning, Error }

public sealed partial class ToastItem : ObservableObject
{
    public string Title { get; init; } = "";
    public string? Message { get; init; }
    public ToastKind Kind { get; init; }
    public string? ActionText { get; init; }
    public Action? Action { get; init; }
    public bool HasAction => ActionText != null;
    public string Icon => Kind switch
    {
        ToastKind.Success => "\uE73E",
        ToastKind.Warning => "\uE7BA",
        ToastKind.Error => "\uEA39",
        _ => "\uE946",
    };
    public string AccentKey => Kind switch
    {
        ToastKind.Success => "SuccessBrush",
        ToastKind.Warning => "WarningBrush",
        ToastKind.Error => "DangerBrush",
        _ => "AccentBrush",
    };
    public System.Windows.Media.Brush Accent => (System.Windows.Media.Brush)Application.Current.FindResource(AccentKey);

    [RelayCommand]
    private void Invoke()
    {
        Action?.Invoke();
        AppServices.Toasts.Dismiss(this);
    }

    [RelayCommand]
    private void Close() => AppServices.Toasts.Dismiss(this);
}

/// <summary>Неблокирующие уведомления в углу главного окна.</summary>
public sealed class ToastService
{
    public ObservableCollection<ToastItem> Items { get; } = new();

    public void Show(string title, string? message = null, ToastKind kind = ToastKind.Info, string? actionText = null, Action? action = null, int seconds = 5)
    {
        var app = Application.Current;
        if (app == null) return;
        app.Dispatcher.BeginInvoke(() =>
        {
            var t = new ToastItem { Title = title, Message = message, Kind = kind, ActionText = actionText, Action = action };
            Items.Add(t);
            while (Items.Count > 4) Items.RemoveAt(0);
            var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(action != null ? Math.Max(seconds, 10) : seconds) };
            timer.Tick += (_, _) => { timer.Stop(); Dismiss(t); };
            timer.Start();
        });
    }

    public void Dismiss(ToastItem t) => Application.Current?.Dispatcher.BeginInvoke(() => Items.Remove(t));
}
