// LanguageStrategy trait implementation for PythonStrategy

#[async_trait]
impl LanguageStrategy for PythonStrategy {
    async fn parse_file(&self, _path: &Path, content: &str) -> Result<AstDag> {
        // Use tree-sitter-python (modern approach)
        let tree = self.parse_with_tree_sitter(content)?;
        Ok(self.convert_tree_to_dag(&tree, content))
    }
}
