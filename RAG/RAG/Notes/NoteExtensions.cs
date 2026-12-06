namespace RAG.Notes
{
    public static class NoteExtensions
    {
        public static IServiceCollection AddNotes(this IServiceCollection services)
        {
            services.AddScoped<INoteService, NoteService>();
            services.AddScoped<INoteMetaService, NoteMetaService>();
            services.AddScoped<INoteFolderService, NoteFolderService>();
            return services;
        }
    }
}
