use sebs_problem::Problem;

#[derive(Problem)]
pub(crate) enum CreateNoteError {
    #[response(status = 422, description = "Note text must not be blank")]
    EmptyText,
}
