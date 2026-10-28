$app = New-Object -ComObject KWPS.Application
try { $app.Visible = $false; $doc = $app.Documents.Open('D:\实验\1\qa\week9-package-20261026\preflight\preview\预检课时.docx',$false,$true); $doc.ExportAsFixedFormat('D:\实验\1\qa\week9-package-20261026\preflight\word.pdf',17); $doc.Close(0); Write-Output $app.Path } finally { $app.Quit() }
