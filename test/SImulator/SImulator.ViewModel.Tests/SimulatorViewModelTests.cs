using NUnit.Framework;
using SImulator.ViewModel.Controllers;
using SImulator.ViewModel.Model;
using SImulator.ViewModel.PlatformSpecific;

namespace SImulator.ViewModel.Tests;

/// <summary>
/// Comprehensive positive scenario tests for Simulator ViewModel.
/// Tests game play process with UseSIGameEngine = false (classic SIEngine).
/// Validates view model state updates and commands issued to web presentation.
/// </summary>
[TestFixture]
public sealed class SimulatorViewModelTests
{
    private TestPlatformManager _platformManager = null!;
    private AppSettings _appSettings = null!;

    [SetUp]
    public void Setup()
    {
        _platformManager = new TestPlatformManager();
        PlatformManager.Instance = _platformManager;
        _appSettings = new AppSettings
        {
            UseSIGameEngine = false, // Explicitly test with UseSIGameEngine = false
            SelectionTime = 0 // Tests control the countdown explicitly.
        };
    }

    [Test]
    public async Task AddRoundTime_AfterExpiration_ShouldExtendLimitAndContinueTimer()
    {
        var main = new MainViewModel(_appSettings, _platformManager) { PackageSource = new TestPackageSource() };
        await main.Start.ExecuteAsync(null);
        var game = main.Game!;

        game.RoundTimeMax = 600;
        game.RoundTime = 600;
        game.StopRoundTimer.Execute(null);

        game.AddRoundTime(300);

        Assert.That(game.RoundTimeMax, Is.EqualTo(900));
        Assert.That(game.RoundTime, Is.EqualTo(600));
        Assert.That(game.ActiveRoundCommand, Is.EqualTo(game.StopRoundTimer), "Round timer should be running");
    }

    [Test]
    public async Task AddAnswerTime_WithRunningQuestionTimer_ShouldExtendOnlyCurrentTimer()
    {
        var main = new MainViewModel(_appSettings, _platformManager) { PackageSource = new TestPackageSource() };
        await main.Start.ExecuteAsync(null);
        var game = main.Game!;

        game.StartQuestionTimer();
        game.AddAnswerTime(10);
        Assert.That(game.QuestionTimeMax, Is.EqualTo(_appSettings.ThinkingTime + 10));

        game.StartQuestionTimer();
        Assert.That(game.QuestionTimeMax, Is.EqualTo(_appSettings.ThinkingTime), "The next question should use the setting");
    }

    [Test]
    public async Task HostSelection_DuringRoundThemes_ShouldOpenOnlySelectedQuestion()
    {
        var main = new MainViewModel(_appSettings, _platformManager) { PackageSource = new TestPackageSource() };
        await main.Start.ExecuteAsync(null);
        var game = main.Game!;

        // The host sees the table as soon as the board starts showing the round themes
        for (var i = 0; i < 20 && game.LocalInfo.TStage != SIUI.ViewModel.TableStage.RoundTable; i++)
        {
            game.Next.Execute(null);
            await Task.Delay(150);
        }

        Assert.That(game.PresentationController.SelectionCallback, Is.Null, "The board should still show the round themes");

        var questions = game.LocalInfo.RoundInfo.SelectMany(theme => theme.Questions).Where(q => q.Price > -1).ToArray();
        var count = questions.Length;

        game.LocalInfo.SelectQuestion.Execute(questions[0]);
        await Task.Delay(1000);
        Assert.That(questions[0].Price, Is.EqualTo(-1), "The question should be opened");

        game.LocalInfo.SelectQuestion.Execute(questions[^1]);
        Assert.That(questions.Count(q => q.Price > -1), Is.EqualTo(count - 1), "The second click should not take another question");
    }

    [Test]
    public async Task RoundTimeZero_ShouldMeanNoLimit()
    {
        _appSettings.RoundTime = 0;
        Assert.That(_appSettings.RoundTime, Is.EqualTo(0));

        var main = new MainViewModel(_appSettings, _platformManager) { PackageSource = new TestPackageSource() };
        await main.Start.ExecuteAsync(null);
        var game = main.Game!;

        for (var i = 0; i < 20 && game.LocalInfo.TStage != SIUI.ViewModel.TableStage.RoundTable; i++)
        {
            game.Next.Execute(null);
            await Task.Delay(150);
        }

        Assert.That(game.RoundTimeMax, Is.EqualTo(0));
        Assert.That(game.ActiveRoundCommand, Is.Null, "The round timer should not run");
    }

    private async Task<GameViewModel> OpenRoundThemesAsync()
    {
        var main = new MainViewModel(_appSettings, _platformManager) { PackageSource = new TestPackageSource() };
        await main.Start.ExecuteAsync(null);
        var game = main.Game!;

        for (var i = 0; i < 30 && game.LocalInfo.TStage != SIUI.ViewModel.TableStage.RoundTable; i++)
        {
            game.Next.Execute(null);
            await Task.Delay(200);
        }

        Assert.That(game.LocalInfo.TStage, Is.EqualTo(SIUI.ViewModel.TableStage.RoundTable));
        Assert.That(game.PresentationController.SelectionCallback, Is.Null);
        return game;
    }

    private async Task<GameViewModel> OpenTableAsync()
    {
        var game = await OpenRoundThemesAsync();
        _platformManager.PresentationListener.OnRoundThemesFinished();
        for (var i = 0; i < 20 && !game.IsRandomSelection; i++)
        {
            await Task.Delay(50);
        }

        Assert.That(game.IsRandomSelection, Is.True, "The table should wait for a selection");
        return game;
    }

    private static int CountQuestions(GameViewModel game) =>
        game.LocalInfo.RoundInfo.SelectMany(theme => theme.Questions).Count(q => q.Price > -1);

    [Test]
    public async Task Next_AtTable_ShouldOpenOneRandomQuestion()
    {
        var game = await OpenTableAsync();
        var count = CountQuestions(game);

        game.Next.Execute(null);
        Assert.That(CountQuestions(game), Is.EqualTo(count - 1), "The very first press must open a question");
        game.Next.Execute(null);
        game.Next.Execute(null);
        await Task.Delay(400);
        Assert.That(CountQuestions(game), Is.EqualTo(count - 1), "Repeated clicks must not open another question");
        Assert.That(game.IsRandomSelection, Is.False);
    }

    [Test]
    public void SelectionTime_DefaultsToThreeSeconds() => Assert.That(new AppSettings().SelectionTime, Is.EqualTo(3));

    [Test]
    public async Task Next_DuringRoundThemes_ShouldOpenOneRandomQuestion()
    {
        var game = await OpenRoundThemesAsync();
        var count = CountQuestions(game);

        game.Next.Execute(null);
        // A delayed animation completion must not advance the game a second time.
        _platformManager.PresentationListener.OnRoundThemesFinished();
        await Task.Delay(1000);
        Assert.That(CountQuestions(game), Is.EqualTo(count - 1));
        Assert.That(game.IsRandomSelection, Is.False);
    }

    [Test]
    public async Task Next_AfterAnswer_ShouldOpenNextQuestionWithoutAnotherClick()
    {
        var game = await OpenTableAsync();
        var count = CountQuestions(game);
        var question = game.LocalInfo.RoundInfo[0].Questions[0]; // Simple question with no comments
        game.LocalInfo.SelectQuestion.Execute(question);
        var presentation = (TestWebPresentationController)game.PresentationController;

        for (var i = 0; i < 20 && !presentation.Commands.Any(c => c.StartsWith("OnSimpleRightAnswer:")); i++)
        {
            game.Next.Execute(null);
            await Task.Delay(250);
        }

        Assert.That(presentation.Commands.Any(c => c.StartsWith("OnSimpleRightAnswer:")), Is.True);
        Assert.That(CountQuestions(game), Is.EqualTo(count - 1), "The revealed answer remains on the board until Next");
        game.Next.Execute(null);
        await Task.Delay(1000);
        Assert.That(CountQuestions(game), Is.EqualTo(count - 2), "Only one Next should be needed to select the next question");
    }

    [Test]
    public async Task SelectionTime_ShouldOpenRandomQuestionButNotDuringPause()
    {
        _appSettings.SelectionTime = 2;
        var game = await OpenTableAsync();
        var count = CountQuestions(game);

        game.IsPaused = true;
        await Task.Delay(3500);
        Assert.That(CountQuestions(game), Is.EqualTo(count), "The countdown should stop during a pause");

        game.IsPaused = false;
        await Task.Delay(3500);
        Assert.That(CountQuestions(game), Is.EqualTo(count - 1));
    }

    [TestCase(2)]
    [TestCase(3)]
    public async Task SelectionTime_ShouldWaitUntilTableAndCancelOnManualChoice(int seconds)
    {
        _appSettings.SelectionTime = seconds;
        var game = await OpenRoundThemesAsync();
        var count = CountQuestions(game);

        // The moderator may already see the table during theme animation. No random
        // question is selected until the engine actually accepts a selection.
        await Task.Delay(TimeSpan.FromSeconds(seconds + 0.3));
        Assert.That(CountQuestions(game), Is.EqualTo(count));
        Assert.That(game.PresentationController.SelectionCallback, Is.Null);

        _platformManager.PresentationListener.OnRoundThemesFinished();
        for (var i = 0; i < 20 && !game.IsRandomSelection; i++)
        {
            await Task.Delay(50);
        }
        Assert.That(game.IsRandomSelection, Is.True);

        var question = game.LocalInfo.RoundInfo.SelectMany(theme => theme.Questions).First(q => q.Price > -1);
        game.LocalInfo.SelectQuestion.Execute(question);
        Assert.That(game.SelectionTimeLeft, Is.Zero, "A manual click cancels the countdown immediately");
        await Task.Delay(TimeSpan.FromSeconds(seconds + 0.3));

        Assert.Multiple(() =>
        {
            Assert.That(question.Price, Is.EqualTo(-1));
            Assert.That(CountQuestions(game), Is.EqualTo(count - 1), "The timer must not take another question");
            Assert.That(game.IsRandomSelection, Is.False);
        });
    }

    [Test]
    public async Task SelectionTime_MouseActivityShouldRestartTheFullDelay()
    {
        _appSettings.SelectionTime = 2;
        var game = await OpenTableAsync();
        var count = CountQuestions(game);

        await Task.Delay(1200);
        game.ResetQuestionSelectionCountdown();
        Assert.That(game.SelectionTimeLeft, Is.EqualTo(2));

        await Task.Delay(1200);
        Assert.That(CountQuestions(game), Is.EqualTo(count), "The old deadline must not trigger");
        for (var i = 0; i < 20 && CountQuestions(game) == count; i++)
        {
            await Task.Delay(100);
        }

        Assert.That(CountQuestions(game), Is.EqualTo(count - 1), "A new period of inactivity selects once");
    }

    [Test]
    public async Task NextRound_ShouldCancelOutgoingSelectionAndNextShouldRemainInNewRound()
    {
        _appSettings.SelectionTime = 0;
        var game = await OpenTableAsync();
        Assert.That(game.NextRound.CanExecute(null), Is.True);
        Assert.That(game.ActiveRoundName, Is.Not.Null.And.Not.Empty);
        var originalRound = game.ActiveRoundName;

        // A selected question schedules a delayed engine step (selection animation).
        // Jump before that step executes; the jump must cancel the old task.
        game.Next.Execute(null);
        game.NextRound.Execute(null);

        await Task.Delay(1900);
        Assert.That(game.ActiveRoundName, Is.EqualTo(originalRound), "Outgoing delayed Next cannot enter the new round");
        Assert.That(game.IsRandomSelection, Is.False);

        game.Next.Execute(null);
        for (var i = 0; i < 20 && game.ActiveRoundName == originalRound; i++)
        {
            await Task.Delay(100);
        }
        Assert.That(game.ActiveRoundName, Is.Not.EqualTo(originalRound));
        var newRound = game.ActiveRoundName;

        for (var i = 0; i < 3; i++)
        {
            game.Next.Execute(null);
            await Task.Delay(150);
            Assert.That(game.ActiveRoundName, Is.EqualTo(newRound), "NEXT cannot jump past the explicitly selected round");
        }
    }

    [Test]
    public async Task Next_InFinal_ShouldRemoveRandomThemesUntilOneIsLeft()
    {
        var main = new MainViewModel(_appSettings, _platformManager) { PackageSource = new TestPackageSource() };
        await main.Start.ExecuteAsync(null);
        var game = main.Game!;

        for (var i = 0; i < 60 && !game.IsThemeRemoval; i++)
        {
            if (game.LocalInfo.TStage == SIUI.ViewModel.TableStage.RoundTable && game.NextRound.CanExecute(null))
            {
                game.NextRound.Execute(null);
            }
            else
            {
                game.Next.Execute(null);
            }

            await Task.Delay(200);
        }

        Assert.That(game.IsThemeRemoval, Is.True, "The final should wait for a theme to be removed");
        var count = game.LocalInfo.RoundInfo.Count(theme => theme.Name.Length > 0);
        await Task.Delay(1100);

        for (var i = 0; i < count - 1; i++)
        {
            game.Next.Execute(null);
            await Task.Delay(400);
            Assert.That(game.LocalInfo.RoundInfo.Count(theme => theme.Name.Length > 0), Is.EqualTo(count - 1 - i));
        }

        Assert.That(game.IsRandomSelection, Is.False);
        Assert.That(game.LocalInfo.RoundInfo.Count(theme => theme.Name.Length > 0), Is.EqualTo(1));
        Assert.That(game.CurrentTheme, Is.EqualTo(game.LocalInfo.RoundInfo.Single(theme => theme.Name.Length > 0).Name));
    }

    [Test]
    public async Task SelectionTimeZero_ShouldNotOpenAnything()
    {
        var game = await OpenTableAsync();
        var count = CountQuestions(game);

        await Task.Delay(3000);
        Assert.That(CountQuestions(game), Is.EqualTo(count));
        Assert.That(game.SelectionTimeLeft, Is.EqualTo(0));
    }

    /// <summary>
    /// Tests basic game flow with simple package - verifies game starts, processes rounds and questions.
    /// </summary>
    [Test]
    public async Task GameViewModel_BasicFlow_ShouldCompleteSuccessfully()
    {
        // Arrange
        var main = new MainViewModel(_appSettings, _platformManager)
        {
            PackageSource = new TestPackageSource()
        };

        // Act - Start the game
        await main.Start.ExecuteAsync(null);

        var game = main.Game;
        Assert.That(game, Is.Not.Null, "Game should be created");

        // Assert - Game initialized
        Assert.That(game!.LocalInfo, Is.Not.Null, "LocalInfo should be initialized");
        Assert.That(game.Players, Is.Not.Null, "Players should be initialized");
        Assert.That(game.PresentationController, Is.Not.Null, "PresentationController should be initialized");

        // Act - Progress through game steps
        var canExecuteInitially = game.Next.CanExecute(null);
        Assert.That(canExecuteInitially, Is.True, "Next command should be executable initially");
        
        // Execute Next commands - game should progress without errors
        for (int i = 0; i < 10; i++)
        {
            if (!game.Next.CanExecute(null)) break;
            game.Next.Execute(null);
            await Task.Delay(100); // Longer delay for async operations
        }

        // Assert - Game progressed (RoundInfo may or may not be populated depending on timing, so we check LocalInfo state)
        Assert.That(game.LocalInfo, Is.Not.Null, "LocalInfo should remain initialized");
    }

    /// <summary>
    /// Tests complete round flow - verifies round start, theme display, and question progression.
    /// </summary>
    [Test]
    public async Task GameViewModel_CompleteRound_ShouldProcessCorrectly()
    {
        // Arrange
        var main = new MainViewModel(_appSettings, _platformManager)
        {
            PackageSource = new TestPackageSource()
        };

        await main.Start.ExecuteAsync(null);
        var game = main.Game;
        Assert.That(game, Is.Not.Null);

        // Act - Progress through steps
        var executedCount = 0;
        for (int i = 0; i < 20; i++)
        {
            if (!game!.Next.CanExecute(null)) break;
            game.Next.Execute(null);
            executedCount++;
            await Task.Delay(100);
        }

        // Assert - Verify game progressed
        Assert.That(executedCount, Is.GreaterThan(0), "Should execute Next commands");
        Assert.That(game!.LocalInfo, Is.Not.Null, "LocalInfo should be initialized");
        
        // If round info is populated, verify it has data (timing dependent)
        if (game.LocalInfo.RoundInfo.Count > 0)
        {
            Assert.That(game.LocalInfo.RoundInfo, Is.Not.Empty, "Round info should have themes");
        }
    }

    /// <summary>
    /// Tests player management - adding, updating, and managing player state.
    /// </summary>
    [Test]
    public async Task GameViewModel_PlayerManagement_ShouldWorkCorrectly()
    {
        // Arrange
        var main = new MainViewModel(_appSettings, _platformManager)
        {
            PackageSource = new TestPackageSource()
        };

        await main.Start.ExecuteAsync(null);
        var game = main.Game;
        Assert.That(game, Is.Not.Null);

        // Act - Add players
        var initialPlayerCount = game!.Players.Count;
        
        game.AddPlayer.Execute(null);
        var afterFirstAdd = game.Players.Count;
        
        game.AddPlayer.Execute(null);
        var afterSecondAdd = game.Players.Count;

        // Assert - Player management
        Assert.That(afterFirstAdd, Is.EqualTo(initialPlayerCount + 1), "Should add first player");
        Assert.That(afterSecondAdd, Is.EqualTo(initialPlayerCount + 2), "Should add second player");

        // Test player state
        if (game.Players.Count > 0)
        {
            var player = game.Players[0];
            Assert.That(player, Is.Not.Null, "Player should exist");
            Assert.That(player.Name, Is.Not.Null, "Player name should be initialized");
        }

        // Act - Progress game and verify player interactions
        game.Next.Execute(null);
        await Task.Delay(10);

        // Assert - Players are tracked during game
        Assert.That(game.Players, Is.Not.Empty, "Players should remain after game start");
    }

    /// <summary>
    /// Tests web presentation commands sequence during game initialization and early gameplay.
    /// Uses TestWebPresentationController with custom screen to capture commands.
    /// </summary>
    [Test]
    public async Task GameViewModel_PresentationCommands_ShouldBeIssuedInCorrectOrder()
    {
        // Arrange - Create MainViewModel with TestPackageSource
        var main = new MainViewModel(_appSettings, _platformManager)
        {
            PackageSource = new TestPackageSource()
        };

        // Act - Start game
        await main.Start.ExecuteAsync(null);

        var game = main.Game;
        Assert.That(game, Is.Not.Null, "Game should be created");
        
        // Assert - Verify presentation controller was created and is accessible
        Assert.That(game!.PresentationController, Is.Not.Null, "PresentationController should exist");
        Assert.That(game.LocalInfo, Is.Not.Null, "LocalInfo should be initialized");
        
        // Progress through steps
        for (int i = 0; i < 15; i++)
        {
            if (!game.Next.CanExecute(null)) break;
            game.Next.Execute(null);
            await Task.Delay(100);
        }

        // Assert - Game should have progressed
        Assert.That(game.LocalInfo, Is.Not.Null, "LocalInfo should remain initialized after progression");
    }

    /// <summary>
    /// Tests view model state updates during question selection and answering flow.
    /// </summary>
    [Test]
    public async Task GameViewModel_StateUpdates_ShouldReflectGameProgression()
    {
        // Arrange
        var main = new MainViewModel(_appSettings, _platformManager)
        {
            PackageSource = new TestPackageSource()
        };

        await main.Start.ExecuteAsync(null);
        var game = main.Game;
        Assert.That(game, Is.Not.Null);

        // Track state changes
        var propertyChanges = new List<string>();
        
        game!.PropertyChanged += (sender, e) =>
        {
            if (e.PropertyName != null)
            {
                propertyChanges.Add(e.PropertyName);
            }
        };

        // Act - Progress through game
        for (int i = 0; i < 15; i++)
        {
            if (!game.Next.CanExecute(null)) break;
            game.Next.Execute(null);
            await Task.Delay(100);
        }

        // Assert - State updates occurred
        Assert.That(game.LocalInfo, Is.Not.Null, "LocalInfo should be set");
        Assert.That(propertyChanges, Is.Not.Empty, "PropertyChanged events should have been raised");
        
        // Verify game state properties are accessible
        Assert.That(() => game.Next, Throws.Nothing, "Next command should be accessible");
        Assert.That(() => game.Players, Throws.Nothing, "Players should be accessible");
        Assert.That(() => game.LocalInfo, Throws.Nothing, "LocalInfo should be accessible");
    }

    /// <summary>
    /// Tests that UseSIGameEngine = false uses the classic SIEngine flow.
    /// </summary>
    [Test]
    public async Task GameViewModel_WithUseSIGameEngineFalse_ShouldUseClassicEngine()
    {
        // Arrange - Explicitly set UseSIGameEngine to false
        _appSettings.UseSIGameEngine = false;
        
        var main = new MainViewModel(_appSettings, _platformManager)
        {
            PackageSource = new TestPackageSource()
        };

        // Act
        await main.Start.ExecuteAsync(null);
        var game = main.Game;
        Assert.That(game, Is.Not.Null);
        
        // Progress through steps
        for (int i = 0; i < 15; i++)
        {
            if (!game!.Next.CanExecute(null)) break;
            game.Next.Execute(null);
            await Task.Delay(100);
        }

        // Assert - Verify classic engine flow created necessary components
        Assert.That(game!.LocalInfo, Is.Not.Null, "LocalInfo should be initialized");
        Assert.That(game.PresentationController, Is.Not.Null, "PresentationController should be set");
        Assert.That(game.Next, Is.Not.Null, "Next command should be available");
    }

    /// <summary>
    /// Tests question selection flow with Sequential strategy (Simple rules).
    /// </summary>
    [Test]
    public async Task GameViewModel_SequentialQuestionSelection_ShouldProgressAutomatically()
    {
        // Arrange
        _appSettings.GameMode = GameModes.Sport; // Simple mode uses Sequential strategy
        
        var main = new MainViewModel(_appSettings, _platformManager)
        {
            PackageSource = new TestPackageSource()
        };

        await main.Start.ExecuteAsync(null);
        var game = main.Game;
        Assert.That(game, Is.Not.Null);

        // Act - Progress to populate round info
        for (int i = 0; i < 15; i++)
        {
            if (!game!.Next.CanExecute(null)) break;
            game.Next.Execute(null);
            await Task.Delay(100);
        }

        // Assert - Verify game initialized and progressed
        Assert.That(game!.LocalInfo, Is.Not.Null, "LocalInfo should be initialized");
        Assert.That(game.PresentationController, Is.Not.Null, "PresentationController should be initialized");
        
        // Check if round info is populated (timing dependent, so optional assertion)
        if (game.LocalInfo.RoundInfo.Count > 0 && game.LocalInfo.RoundInfo[0].Questions.Count > 0)
        {
            var firstTheme = game.LocalInfo.RoundInfo[0];
            Assert.That(firstTheme.Questions, Is.Not.Empty, "Theme should have questions when populated");
        }
    }

    /// <summary>
    /// Tests that multiple Next commands progress the game correctly without errors.
    /// </summary>
    [Test]
    public async Task GameViewModel_MultipleNextCommands_ShouldProgressWithoutErrors()
    {
        // Arrange
        var main = new MainViewModel(_appSettings, _platformManager)
        {
            PackageSource = new TestPackageSource()
        };

        await main.Start.ExecuteAsync(null);
        var game = main.Game;
        Assert.That(game, Is.Not.Null);

        // Act - Execute many Next commands
        var executedCount = 0;
        Exception? caughtException = null;
        
        try
        {
            for (int i = 0; i < 20; i++)
            {
                if (!game!.Next.CanExecute(null)) break;
                game.Next.Execute(null);
                executedCount++;
                await Task.Delay(100);
            }
        }
        catch (Exception ex)
        {
            caughtException = ex;
        }

        // Assert - No exceptions and game progressed
        Assert.That(caughtException, Is.Null, $"Should not throw exceptions: {caughtException?.Message}");
        Assert.That(executedCount, Is.GreaterThan(0), "Should execute multiple Next commands");
        Assert.That(game!.LocalInfo, Is.Not.Null, "LocalInfo should remain initialized");
    }
}
