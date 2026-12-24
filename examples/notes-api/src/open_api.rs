use utoipa_axum::router::OpenApiRouter;

macro_rules! route {
    ($section:ident, $handler:path) => {{
        $crate::open_api::tagged(
            $crate::open_api::Section::$section,
            utoipa_axum::router::OpenApiRouter::new().routes(utoipa_axum::routes!($handler)),
        )
    }};
}
pub(crate) use route;

pub(crate) fn tagged<S: Clone + Send + Sync + 'static>(
    section: Section,
    mut router: OpenApiRouter<S>,
) -> OpenApiRouter<S> {
    section.tag(router.get_openapi_mut());
    router
}

pub(crate) enum Section {
    Notes,
}

impl Section {
    pub(crate) fn tag(self, spec: &mut utoipa::openapi::OpenApi) {
        let name = match self {
            Self::Notes => "notes",
        };
        for path in spec.paths.paths.values_mut() {
            for op in [&mut path.get, &mut path.post].into_iter().flatten() {
                op.tags = Some(vec![name.to_owned()]);
            }
        }
    }
}
