use math_bank_render::{Block, Result, print_html, prototype_document, write_docx};
use std::{fs, path::PathBuf};

fn main() -> Result<()> {
    let directory = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or_else(|| math_bank_render::RenderError::Invalid("请显式指定独立输出目录".into()))?;
    fs::create_dir_all(&directory)?;
    let document = prototype_document();
    fs::write(
        directory.join("prototype-print.html"),
        print_html(&document)?,
    )?;
    write_docx(&document, &directory.join("prototype.docx"))?;
    if let Some(Block::Figure { value }) = document.questions[0]
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Figure { .. }))
    {
        fs::write(directory.join("prototype-svg.png"), &value.png)?;
    }
    println!(
        "原型已生成；Word/WPS、WebView2 PDF与字体真实验收另行记录。输出目录：{}",
        directory.display()
    );
    Ok(())
}
