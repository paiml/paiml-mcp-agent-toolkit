proptest! {
    #[test]
    fn test_render_idempotent(var_value in "[a-zA-Z0-9_-]+") {
        let yaml = r#"
name: test
description: Test
category: test
priority: high
prompt: "Test ${VAR}"
"#;
        let prompt = WorkflowPrompt::from_yaml(yaml).expect("internal error");
        let mut vars = HashMap::new();
        vars.insert("VAR".to_string(), var_value);

        let rendered1 = prompt.render(&vars);
        let rendered2 = prompt.render(&vars);
        prop_assert_eq!(rendered1, rendered2);
    }

}
