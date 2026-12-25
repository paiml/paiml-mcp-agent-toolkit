
    // ===== IntentClassifier::new() tests =====

    #[test]
    fn test_intent_classifier_new_default_values() {
        let classifier = IntentClassifier::new();
        assert_eq!(classifier.grace_period_hours, 48);
        assert!((classifier.code_overlap_threshold - 0.8).abs() < f64::EPSILON);
        assert!(!classifier.hallucination_keywords.is_empty());
        assert!(!classifier.iteration_keywords.is_empty());
    }

    #[test]
    fn test_intent_classifier_default_trait() {
        let classifier = IntentClassifier::default();
        assert_eq!(classifier.grace_period_hours, 48);
    }

    #[test]
    fn test_hallucination_keywords_present() {
        let classifier = IntentClassifier::new();
        assert!(classifier
            .hallucination_keywords
            .contains(&"fix".to_string()));
        assert!(classifier
            .hallucination_keywords
            .contains(&"bug".to_string()));
        assert!(classifier
            .hallucination_keywords
            .contains(&"broken".to_string()));
        assert!(classifier
            .hallucination_keywords
            .contains(&"error".to_string()));
        assert!(classifier
            .hallucination_keywords
            .contains(&"regress".to_string()));
        assert!(classifier
            .hallucination_keywords
            .contains(&"fail".to_string()));
        assert!(classifier
            .hallucination_keywords
            .contains(&"incorrect".to_string()));
        assert!(classifier
            .hallucination_keywords
            .contains(&"wrong".to_string()));
    }

    #[test]
    fn test_iteration_keywords_present() {
        let classifier = IntentClassifier::new();
        assert!(classifier
            .iteration_keywords
            .contains(&"refactor".to_string()));
        assert!(classifier
            .iteration_keywords
            .contains(&"improve".to_string()));
        assert!(classifier
            .iteration_keywords
            .contains(&"enhance".to_string()));
        assert!(classifier
            .iteration_keywords
            .contains(&"optimize".to_string()));
        assert!(classifier
            .iteration_keywords
            .contains(&"cleanup".to_string()));
        assert!(classifier.iteration_keywords.contains(&"add".to_string()));
        assert!(classifier
            .iteration_keywords
            .contains(&"extend".to_string()));
    }

    // ===== analyze_commit_message tests =====







    // ===== analyze_issue_linkage tests =====






    // ===== analyze_code_churn tests =====







    // ===== analyze_test_changes tests =====





    // ===== analyze_temporal_context tests =====




