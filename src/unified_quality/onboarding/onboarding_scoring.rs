// TeamOnboarding private helper methods: relevance scoring, engagement scoring,
// phase progress calculation, achievement calculation, phase progression

impl TeamOnboarding {
    /// Calculate tutorial relevance to team preferences
    fn calculate_relevance(&self, tutorial: &Tutorial, preferences: &TeamPreferences) -> f64 {
        let mut relevance: f64 = 0.0;

        // Language relevance
        if preferences.languages.iter().any(|lang| {
            tutorial
                .description
                .to_lowercase()
                .contains(&lang.to_lowercase())
        }) {
            relevance += 0.3;
        }

        // Learning style alignment
        match preferences.learning_style {
            LearningStyle::Practical => {
                if tutorial.exercises.len() > 2 {
                    relevance += 0.2;
                }
            }
            LearningStyle::Theoretical => {
                if matches!(tutorial.content, TutorialContent::Documentation { .. }) {
                    relevance += 0.2;
                }
            }
            _ => relevance += 0.1,
        }

        // Experience level adjustment
        match preferences.team_info.experience_level {
            ExperienceLevel::Junior => {
                if tutorial.duration_minutes <= 30 {
                    relevance += 0.2;
                }
            }
            ExperienceLevel::Senior => {
                if tutorial.exercises.len() > 1 {
                    relevance += 0.2;
                }
            }
            _ => relevance += 0.1,
        }

        relevance.min(1.0_f64)
    }

    /// Calculate engagement score
    #[provable_contracts_macros::contract("onboarding-alerts-v1.yaml", equation = "engagement_score_bounded")]
    fn calculate_engagement_score(&self, session: &OnboardingSession) -> f64 {
        let tutorial_ratio = if session.progress.tutorials_total == 0 {
            0.0
        } else {
            f64::from(session.progress.tutorials_completed)
                / f64::from(session.progress.tutorials_total)
        };

        let exercise_bonus = (f64::from(session.progress.exercises_completed) * 0.1).min(0.3);
        let improvement_bonus = (f64::from(session.progress.quality_improvements) * 0.05).min(0.2);

        ((tutorial_ratio + exercise_bonus + improvement_bonus) * 100.0).min(100.0)
    }

    /// Calculate current phase progress
    #[provable_contracts_macros::contract("onboarding-alerts-v1.yaml", equation = "phase_progress_bounded")]
    fn calculate_phase_progress(&self, session: &OnboardingSession) -> f64 {
        let phase_tutorials = self
            .tutorials
            .get_tutorials_for_phase(&session.current_phase);
        if phase_tutorials.is_empty() {
            return 0.0;
        }
        let completed_in_phase = phase_tutorials
            .iter()
            .filter(|t| session.completed_tutorials.contains(&t.id))
            .count();

        (completed_in_phase as f64 / phase_tutorials.len() as f64) * 100.0
    }

    /// Calculate achievements earned
    fn calculate_achievements(&self, session: &OnboardingSession) -> Vec<Achievement> {
        let mut achievements = Vec::new();

        if session.progress.tutorials_completed >= 5 {
            achievements.push(Achievement {
                id: "tutorial_enthusiast".to_string(),
                name: "Tutorial Enthusiast".to_string(),
                description: "Completed 5 tutorials".to_string(),
                earned_at: session.started_at,
            });
        }

        if session.progress.exercises_completed >= 10 {
            achievements.push(Achievement {
                id: "hands_on_learner".to_string(),
                name: "Hands-on Learner".to_string(),
                description: "Completed 10 exercises".to_string(),
                earned_at: session.started_at,
            });
        }

        if session.progress.engagement_score >= 90.0 {
            achievements.push(Achievement {
                id: "quality_champion".to_string(),
                name: "Quality Champion".to_string(),
                description: "Achieved 90% engagement score".to_string(),
                earned_at: session.started_at,
            });
        }

        achievements
    }

    /// Get next phase in progression
    #[provable_contracts_macros::contract("onboarding-alerts-v1.yaml", equation = "onboarding_phase_terminal")]
    fn next_phase(&self, current: &OnboardingPhase) -> OnboardingPhase {
        match current {
            OnboardingPhase::Introduction => OnboardingPhase::MonitoringSetup,
            OnboardingPhase::MonitoringSetup => OnboardingPhase::MetricsLearning,
            OnboardingPhase::MetricsLearning => OnboardingPhase::EnforcementConfig,
            OnboardingPhase::EnforcementConfig => OnboardingPhase::AutomationSetup,
            OnboardingPhase::AutomationSetup => OnboardingPhase::AdvancedFeatures,
            OnboardingPhase::AdvancedFeatures => OnboardingPhase::ProductionReady,
            OnboardingPhase::ProductionReady => OnboardingPhase::ProductionReady,
        }
    }

    /// Get recommended quality mode for phase
    fn recommended_quality_mode(&self, phase: &OnboardingPhase) -> QualityMode {
        match phase {
            OnboardingPhase::Introduction => QualityMode::Observe,
            OnboardingPhase::MonitoringSetup => QualityMode::Observe,
            OnboardingPhase::MetricsLearning => QualityMode::Advise,
            OnboardingPhase::EnforcementConfig => QualityMode::Guide,
            OnboardingPhase::AutomationSetup => QualityMode::Enforce,
            OnboardingPhase::AdvancedFeatures => QualityMode::Enforce,
            OnboardingPhase::ProductionReady => QualityMode::Enforce,
        }
    }
}

#[cfg(test)]
mod onboarding_scoring_coverage_tests {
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
    fn test_onboarding_scoring_all_branches_and_zero_guards() {
        let onboarding = TeamOnboarding::new(make_config());
        let tut_prac = make_tutorial("t1", "Learn Rust fast", 20, 3, false);
        let tut_doc = make_tutorial("t2", "Theory guide", 45, 0, true);

        // calculate_relevance: Practical+Junior, Theoretical+Senior, Mixed+Mid
        let r1 = onboarding.calculate_relevance(
            &tut_prac,
            &make_prefs(LearningStyle::Practical, ExperienceLevel::Junior),
        );
        assert!(r1 > 0.5 && r1 <= 1.0);
        let r2 = onboarding.calculate_relevance(
            &tut_doc,
            &make_prefs(LearningStyle::Theoretical, ExperienceLevel::Senior),
        );
        assert!(r2 >= 0.2);
        let r3 = onboarding.calculate_relevance(
            &tut_prac,
            &make_prefs(LearningStyle::Balanced, ExperienceLevel::Intermediate),
        );
        assert!(r3 > 0.0);
        let r4 = onboarding.calculate_relevance(
            &tut_prac,
            &make_prefs(LearningStyle::Practical, ExperienceLevel::Senior),
        );
        assert!(r4 > 0.5);
        // Cover false branches of Practical (<=2 exercises), Theoretical (non-doc), Junior (>30 min)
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

        // Zero-denominator guards (tutorials_total == 0, empty phase tutorials)
        let mut session = OnboardingSession {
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

        // Populated engagement, phase progress, and all 3 achievements
        session.current_phase = OnboardingPhase::Introduction;
        let intro_tuts = onboarding
            .tutorials
            .get_tutorials_for_phase(&OnboardingPhase::Introduction);
        if let Some(first) = intro_tuts.first() {
            session.completed_tutorials.push(first.id.clone());
        }
        session.progress.tutorials_completed = 5;
        session.progress.tutorials_total = 10;
        session.progress.exercises_completed = 10;
        session.progress.quality_improvements = 4;
        session.progress.engagement_score = 95.0;
        assert!(onboarding.calculate_engagement_score(&session) > 50.0);
        assert!(onboarding.calculate_phase_progress(&session) >= 0.0);
        assert_eq!(onboarding.calculate_achievements(&session).len(), 3);

        // next_phase & recommended_quality_mode across all 7 phases
        let all_phases = [
            OnboardingPhase::Introduction,
            OnboardingPhase::MonitoringSetup,
            OnboardingPhase::MetricsLearning,
            OnboardingPhase::EnforcementConfig,
            OnboardingPhase::AutomationSetup,
            OnboardingPhase::AdvancedFeatures,
            OnboardingPhase::ProductionReady,
        ];
        for p in &all_phases {
            let _ = onboarding.next_phase(p);
            let _ = onboarding.recommended_quality_mode(p);
        }
        assert_eq!(
            onboarding.next_phase(&OnboardingPhase::ProductionReady),
            OnboardingPhase::ProductionReady
        );
    }
}
