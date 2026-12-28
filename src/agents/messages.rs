#![cfg_attr(coverage_nightly, coverage(off))]
use super::{AgentError, AgentResponse};
use actix::prelude::*;

#[derive(Message, Clone, Debug)]
#[rtype(result = "Result<AgentResponse, AgentError>")]
/// Analyze message.
pub struct AnalyzeMessage {
    pub code: String,
}

#[derive(Message, Clone, Debug)]
#[rtype(result = "Result<AgentResponse, AgentError>")]
/// Transform message.
pub struct TransformMessage {
    pub code: String,
}

#[derive(Message, Clone, Debug)]
#[rtype(result = "Result<AgentResponse, AgentError>")]
/// Validate message.
pub struct ValidateMessage {
    pub metrics: crate::modules::analyzer::Metrics,
    pub thresholds: crate::modules::validator::Thresholds,
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_analyze_message_creation() {
        let msg = AnalyzeMessage {
            code: "fn main() {}".to_string(),
        };

        assert_eq!(msg.code, "fn main() {}");
    }

    #[test]
    fn test_transform_message_creation() {
        let msg = TransformMessage {
            code: "fn main() {}".to_string(),
        };

        assert_eq!(msg.code, "fn main() {}");
    }

    #[test]
    fn test_analyze_message_clone() {
        let msg = AnalyzeMessage {
            code: "test".to_string(),
        };

        let cloned = msg.clone();
        assert_eq!(cloned.code, msg.code);
    }

    #[test]
    fn test_transform_message_clone() {
        let msg = TransformMessage {
            code: "test".to_string(),
        };

        let cloned = msg.clone();
        assert_eq!(cloned.code, msg.code);
    }

    #[test]
    fn test_analyze_message_debug() {
        let msg = AnalyzeMessage {
            code: "test".to_string(),
        };

        let debug_str = format!("{:?}", msg);
        assert!(debug_str.contains("AnalyzeMessage"));
    }

    #[test]
    fn test_transform_message_debug() {
        let msg = TransformMessage {
            code: "test".to_string(),
        };

        let debug_str = format!("{:?}", msg);
        assert!(debug_str.contains("TransformMessage"));
    }
}
