use super::*;
use std::time::SystemTime;

fn make_tutorial(id: &str, desc: &str, duration: u32, exercises: usize, doc: bool) -> Tutorial {
    let ex: Vec<Exercise> = (0..exercises)
        .map(|i| Exercise {
            name: format!("ex-{i}"),
            instructions: "do it".into(),
            starting_files: HashMap::new(),
            expected_outcome: "pass".into(),
            validation: vec![],
            hints: vec![],
        })
        .collect();
    Tutorial {
        id: id.into(),
        name: id.into(),
        description: desc.into(),
        duration_minutes: duration,
        prerequisites: vec![],
        objectives: vec![],
        content: if doc {
            TutorialContent::Documentation {
                title: "doc".into(),
                content: "# doc".into(),
                examples: vec![],
            }
        } else {
            TutorialContent::Walkthrough { steps: vec![] }
        },
        exercises: ex,
        success_criteria: vec![],
    }
}

fn make_prefs(style: LearningStyle, exp: ExperienceLevel) -> TeamPreferences {
    TeamPreferences {
        languages: vec!["rust".into()],
        learning_style: style,
        notifications: NotificationPreference {
            daily_updates: false,
            weekly_summaries: false,
            achievements: true,
            celebrations: false,
        },
        philosophy: QualityPhilosophy::default(),
        team_info: TeamInfo {
            size: 4,
            experience_level: exp,
            project_type: ProjectType::WebApplication,
            quality_maturity: QualityMaturity::Basic,
        },
    }
}

fn make_config() -> OnboardingConfig {
    OnboardingConfig {
        interactive_mode: true,
        personalization: true,
        track_progress: true,
        gamification: GamificationConfig {
            achievements: true,
            badges: true,
            leaderboards: false,
            points: true,
        },
    }
}

#[test]
fn test_onboarding_relevance_and_zero_guards() {
    let onboarding = TeamOnboarding::new(make_config());
    let tut_prac = make_tutorial("t1", "Learn Rust fast", 20, 3, false);
    let tut_doc = make_tutorial("t2", "Theory guide", 45, 0, true);

    assert!(
        onboarding.calculate_relevance(
            &tut_prac,
            &make_prefs(LearningStyle::Practical, ExperienceLevel::Junior),
        ) > 0.5
    );
    assert!(
        onboarding.calculate_relevance(
            &tut_doc,
            &make_prefs(LearningStyle::Theoretical, ExperienceLevel::Senior),
        ) >= 0.2
    );
    assert!(
        onboarding.calculate_relevance(
            &tut_prac,
            &make_prefs(LearningStyle::Balanced, ExperienceLevel::Intermediate),
        ) > 0.0
    );
    assert!(
        onboarding.calculate_relevance(
            &tut_prac,
            &make_prefs(LearningStyle::Practical, ExperienceLevel::Senior),
        ) > 0.5
    );
    assert_eq!(
        onboarding.calculate_relevance(
            &tut_doc,
            &make_prefs(LearningStyle::Practical, ExperienceLevel::Junior),
        ),
        0.0
    );
    assert!(
        onboarding.calculate_relevance(
            &tut_prac,
            &make_prefs(LearningStyle::Theoretical, ExperienceLevel::Senior),
        ) >= 0.3
    );

    let session = OnboardingSession {
        team_id: "team-1".into(),
        current_phase: OnboardingPhase::ProductionReady,
        started_at: SystemTime::now(),
        completed_tutorials: vec![],
        quality_mode: QualityMode::Observe,
        progress: OnboardingProgress {
            tutorials_completed: 0,
            tutorials_total: 0,
            exercises_completed: 0,
            quality_improvements: 0,
            engagement_score: 0.0,
            days_active: 1,
        },
        preferences: make_prefs(LearningStyle::Practical, ExperienceLevel::Junior),
    };
    assert_eq!(onboarding.calculate_engagement_score(&session), 0.0);
    assert_eq!(onboarding.calculate_phase_progress(&session), 0.0);
    assert!(onboarding.calculate_achievements(&session).is_empty());
}

#[test]
fn test_onboarding_achievements_and_phases() {
    let onboarding = TeamOnboarding::new(make_config());
    let intro_tuts = onboarding
        .tutorials
        .get_tutorials_for_phase(&OnboardingPhase::Introduction);
    let session = OnboardingSession {
        team_id: "team-1".into(),
        current_phase: OnboardingPhase::Introduction,
        started_at: SystemTime::now(),
        completed_tutorials: intro_tuts.iter().take(1).map(|t| t.id.clone()).collect(),
        quality_mode: QualityMode::Observe,
        progress: OnboardingProgress {
            tutorials_completed: 5,
            tutorials_total: 10,
            exercises_completed: 10,
            quality_improvements: 4,
            engagement_score: 95.0,
            days_active: 3,
        },
        preferences: make_prefs(LearningStyle::Practical, ExperienceLevel::Junior),
    };
    assert!(onboarding.calculate_engagement_score(&session) > 50.0);
    assert!(onboarding.calculate_phase_progress(&session) >= 0.0);
    assert_eq!(onboarding.calculate_achievements(&session).len(), 3);

    for p in [
        OnboardingPhase::Introduction,
        OnboardingPhase::MonitoringSetup,
        OnboardingPhase::MetricsLearning,
        OnboardingPhase::EnforcementConfig,
        OnboardingPhase::AutomationSetup,
        OnboardingPhase::AdvancedFeatures,
        OnboardingPhase::ProductionReady,
    ] {
        let _ = onboarding.next_phase(&p);
        let _ = onboarding.recommended_quality_mode(&p);
    }
    assert_eq!(
        onboarding.next_phase(&OnboardingPhase::ProductionReady),
        OnboardingPhase::ProductionReady
    );
}
